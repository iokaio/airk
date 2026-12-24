# SPDX-License-Identifier: Apache-2.0
"""Generated-package controls for rehearsal admission. No installer is launched."""

import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import tarfile
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("rehearse", ROOT / "scripts/upgrade-rehearsal/rehearse.py")
rehearse = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(rehearse)
guard = rehearse.settings_guard


class RehearsalTests(unittest.TestCase):
    def setUp(self):
        # The folder is ignored by Git, so a fresh checkout does not have it.
        artifacts = ROOT / "artifacts"
        artifacts.mkdir(exist_ok=True)
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory(dir=artifacts))).resolve()
        self.args = SimpleNamespace(old=self.root / "old.exe", new=self.root / "new.exe",
                                    old_sha256=hashlib.sha256(b"old").hexdigest(),
                                    new_sha256=hashlib.sha256(b"new").hexdigest())
        self.args.old.write_bytes(b"old")
        self.args.new.write_bytes(b"new")
        self.probe = dict(pointer=str(self.root / "current.json"), paths=[], jobs=[], processes=[], commands=[], identity="fixture")

    def test_valid_package_digests(self):
        self.assertEqual(rehearse.validate_packages(self.args, "exe", self.args.old_sha256),
                         (self.args.old_sha256, self.args.new_sha256))

    def test_refuses_unpublished_predecessor_digest_first(self):
        with self.assertRaisesRegex(ValueError, "published"):
            rehearse.validate_packages(self.args, "exe", "0" * 64)

    def test_refuses_altered_package_on_either_side(self):
        for path, original in [(self.args.old, b"old"), (self.args.new, b"new")]:
            with self.subTest(path=path.name):
                path.write_bytes(b"altered")
                with self.assertRaisesRegex(ValueError, "mismatch"):
                    rehearse.validate_packages(self.args, "exe", self.args.old_sha256)
                path.write_bytes(original)

    def test_refuses_wrong_kind_and_repeated_packages(self):
        with self.assertRaisesRegex(ValueError, "standalone"):
            rehearse.validate_packages(self.args, "dmg", self.args.old_sha256)
        self.args.new_sha256 = self.args.old_sha256
        with self.assertRaisesRegex(ValueError, "distinct"):
            rehearse.validate_packages(self.args, "exe", self.args.old_sha256)

    def test_refuses_occupied_account_regardless_of_indicator(self):
        self.assertIsNone(rehearse.choose_install(self.probe, None, "Windows"))
        for key in ("paths", "jobs", "processes", "commands"):
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "Existing AIRK"):
                rehearse.choose_install(dict(self.probe, **{key: ["occupied"]}), None, "Windows")

    def created(self, run, *, install_id="a" * 32, moved=False, **changes):
        """The receipt of a rehearsal run and the installation that it left behind."""
        folder = self.root / ("upgrade-" + run)
        folder.mkdir()
        report = {"preflight": dict(self.probe), "install_id": install_id, "roots": self.folders(run, ident=install_id),
                  "admitted_existing": False, "mounts": []}
        if moved:
            report["replaced"] = {"roots": self.folders(run, "1.10.0", ident=install_id)}
        report.update(changes)
        (folder / "receipt.json").write_text(json.dumps(report), encoding="utf-8")
        return {"install_id": install_id, "version": "1.10.0" if "replaced" in report else "1.9.0",
                "installed_by": {"installer": "inno"}, "locations": report.get("replaced", report)["roots"]}

    def folders(self, run, version="1.9.0", *, ident="a" * 32, program=None):
        """The five folders that a run names to the Windows installer, written out by hand."""
        folder = self.root / ("upgrade-" + run)
        base, below = (folder, "") if version == "1.9.0" else (folder / "replacement", f"trim/{ident}/state-3/")
        return {"program": str(program or folder / "program"),
                "data": str(base / "data-home" / (below + "data/indexes")),
                "state": str(base / "data-home" / (below + "state/service")),
                "cache": str(base / "cache-home" / (below + "cache/service")),
                "logs": str(base / "cache-home" / (below + "logs/service"))}

    def link(self, place, target):
        """A folder link at `place`. Windows needs no extra right for a junction."""
        place.parent.mkdir(parents=True, exist_ok=True)
        target.mkdir(parents=True, exist_ok=True)
        if os.name == "nt":
            import _winapi
            _winapi.CreateJunction(str(target), str(place))
        else:
            place.symlink_to(target, target_is_directory=True)

    def test_only_an_installation_with_a_creation_receipt_is_replaced_or_purged(self):
        self.enterContext(patch.object(rehearse, "ARTIFACTS", self.root))
        with self.assertRaisesRegex(ValueError, "does not exist"):
            rehearse.choose_install(self.probe, self.root, "Windows", created_by="first")
        installed = self.created("first")
        program = Path(installed["locations"]["program"])
        Path(self.probe["pointer"]).touch()
        for named in ({"existing": program}, {"existing": None, "remove": program}):
            with self.subTest(named=named), patch.object(rehearse, "read_install", return_value=installed):
                choose = lambda **changes: rehearse.choose_install(
                    self.probe, system="Windows", **{**named, "created_by": "first", **changes})
                self.assertEqual(choose(), installed)
                for run in (None, ""):
                    with self.assertRaisesRegex(ValueError, "--created-by"):
                        choose(created_by=run)
                with self.assertRaises(FileNotFoundError):
                    choose(created_by="absent")
                with self.assertRaisesRegex(ValueError, "Name a rehearsal run"):
                    choose(created_by="../first")
        with patch.object(rehearse, "read_install", return_value=installed):
            with self.assertRaisesRegex(ValueError, "exact recorded"):
                rehearse.choose_install(self.probe, self.root / "other", "Windows", created_by="first")
            with self.assertRaisesRegex(ValueError, "--created-by"):
                rehearse.choose_install(self.probe, None, "Windows", created_by="first")

    def test_a_creation_receipt_binds_identity_installation_and_run_folders(self):
        self.enterContext(patch.object(rehearse, "ARTIFACTS", self.root))
        installed = self.created("first")
        accept = lambda run, value: rehearse.created_installation(run, value, self.probe, "Windows")
        self.assertEqual(accept("first", installed)["install_id"], installed["install_id"])
        for changed, message in (({"install_id": "b" * 32}, "does not record"), ({"version": "1.10.0"}, "did not name"),
                                 ({"locations": {**installed["locations"], "data": str(self.root / "real")}}, "does not record")):
            with self.subTest(changed=changed), self.assertRaisesRegex(ValueError, message):
                accept("first", {**installed, **changed})
        for key, value in (("identity", "another"), ("pointer", "elsewhere"), ("wsl_distro", "Ubuntu")):
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "different identity"):
                rehearse.created_installation("first", installed, dict(self.probe, **{key: value}), "Windows")
        # The new folders of a replacement are checked like the first ones.
        self.assertIn("replaced", accept("moved", self.created("moved", moved=True)))
        for number, (name, first, second) in enumerate((
                ("a first folder elsewhere", {"data": self.root / "real"}, None),
                ("an escaping folder", {"data": self.root / "upgrade-outside-1/../real"}, None),
                ("another first folder of the run", {"data": self.root / "upgrade-outside-2/state"}, None),
                ("another first program of the run", {"program": self.root / "upgrade-outside-3/second"}, None),
                ("a new folder elsewhere", {}, {"data": self.root / "real"}),
                ("another new folder of the run", {}, {"cache": self.root / "upgrade-outside-5/replacement/cache"}),
                ("another new program", {}, {"program": self.root / "upgrade-outside-6/second"}))):
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, "did not name"):
                run = f"outside-{number}"
                report = {"roots": {**self.folders(run), **{role: str(path) for role, path in first.items()}}}
                if second is not None:
                    report["replaced"] = {"roots": {**self.folders(run, "1.10.0"),
                                                    **{role: str(path) for role, path in second.items()}}}
                accept(run, self.created(run, **report))
        # The names are right, but a link in the path leads to another place.
        for run, moved, place in (("linked", False, "data-home"), ("relinked", True, "replacement/data-home"),
                                  ("program-link", True, "program")):
            with self.subTest(run=run):
                linked = self.created(run, moved=moved)
                accept(run, linked)
                self.link(self.root / ("upgrade-" + run) / place, self.root / "real-target")
                with self.assertRaisesRegex(ValueError, "link in its path"):
                    accept(run, linked)

    def test_a_replaced_predecessor_is_traced_to_the_run_that_created_it(self):
        self.enterContext(patch.object(rehearse, "ARTIFACTS", self.root))
        first = self.created("first")
        fresh = lambda run: self.folders(run, "1.10.0", program=first["locations"]["program"])
        report = {"roots": first["locations"], "admitted_existing": True}
        second = self.created("second", created_by="first", replaced={"roots": fresh("second")}, **report)
        self.assertEqual(rehearse.created_installation("second", second, self.probe, "Windows")["created_by"], "first")
        for run, changes, message in (("unnamed", {}, "operator-supplied"),
                                      ("itself", {"created_by": "itself"}, "operator-supplied"),
                                      ("stranger", {"created_by": "first", "install_id": "b" * 32}, "does not record"),
                                      ("escaped", {"created_by": "first", "replaced": {
                                          "roots": {**fresh("escaped"), "state": str(self.root / "real")}}}, "did not name")):
            with self.subTest(run=run), self.assertRaisesRegex(ValueError, message):
                rehearse.created_installation(run, self.created(
                    run, **{**report, "replaced": {"roots": fresh(run)}, **changes}), self.probe, "Windows")

    def test_refuses_pointer_with_wrong_digest(self):
        record = self.root / "install-record.json"
        record.write_text("{}", encoding="utf-8")
        pointer = Path(self.probe["pointer"])
        pointer.write_text(json.dumps({"program": str(self.root), "record": record.name,
                                       "record_sha256": "0" * 64}), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "do not agree"):
            rehearse.read_install(pointer)

    def test_linux_extraction_refuses_traversal_links_and_duplicates(self):
        for case in ("traversal", "link", "duplicate", "multiple-roots"):
            with self.subTest(case=case):
                archive = self.root / (case + ".tar.gz")
                with tarfile.open(archive, "w:gz") as package:
                    member = tarfile.TarInfo("pkg/install.sh")
                    member.size = 3
                    package.addfile(member, io.BytesIO(b"abc"))
                    extra = tarfile.TarInfo({"traversal": "pkg/../outside", "link": "pkg/link",
                                             "duplicate": "pkg/install.sh", "multiple-roots": "second/other"}[case])
                    if case == "link":
                        extra.type = tarfile.SYMTYPE
                        extra.linkname = "../outside"
                    package.addfile(extra)
                with self.assertRaisesRegex(ValueError, "unsafe Linux package"):
                    rehearse.unpack(archive, self.root / "extract")
                self.assertFalse((self.root / "extract").exists())

    def test_both_installations_name_folders_of_their_run(self):
        program, ident = self.root / "program", "c" * 32
        selected = rehearse.bases(self.root / "replacement", "Windows")
        windows = rehearse.install_command("Windows", self.args.new, program, selected, self.root / "upgrade.log")
        self.assertEqual(windows, [self.args.new, "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART",
                                   f"/LOG={self.root / 'upgrade.log'}", f"/DIR={program}",
                                   f"/DATA={self.root / 'replacement/data-home'}",
                                   f"/CACHE={self.root / 'replacement/cache-home'}"])
        for version, below in (("1.9.0", ""), ("1.9.201", f"trim/{ident}/"),
                               ("1.9.202", f"trim/{ident}/state-3/"), ("1.10.0", f"trim/{ident}/state-3/")):
            with self.subTest(version=version):
                self.assertEqual(rehearse.locations(version, ident, program, selected, "Windows"), {
                    "program": program, "data": selected["data"] / (below + "data/indexes"),
                    "state": selected["data"] / (below + "state/service"),
                    "cache": selected["cache"] / (below + "cache/service"),
                    "logs": selected["cache"] / (below + "logs/service")})
        unix = rehearse.bases(self.root, "Linux")
        self.assertEqual(rehearse.install_command("Linux", "install.sh", program, unix, None),
                         ["/bin/sh", "install.sh", "--silent", "--program-dir", program,
                          "--data-dir", self.root / "data", "--state-dir", self.root / "state",
                          "--cache-dir", self.root / "cache", "--logs-dir", self.root / "logs"])
        self.assertEqual(rehearse.locations("1.9.0", ident, program, unix, "Linux"), {"program": program, **unix})
        self.assertEqual(rehearse.locations("1.10.0", ident, program, unix, "Linux")["state"],
                         self.root / "state/trim" / ident / "state-3/state/service")

    def test_an_installation_outside_the_named_folders_is_refused(self):
        program, selected = self.root / "program", rehearse.bases(self.root / "replacement", "Windows")
        expected = rehearse.locations("1.10.0", "c" * 32, program, selected, "Windows")
        installed = {"version": "1.10.0", "install_id": "c" * 32,
                     "locations": {role: str(path) for role, path in expected.items()}}
        rehearse.require_locations(installed, program, selected, "Windows")
        for role in rehearse.ROLES:
            moved = {**installed, "locations": {**installed["locations"], role: str(self.root / "elsewhere")}}
            with self.subTest(role=role), self.assertRaisesRegex(ValueError, "folders that this run named"):
                rehearse.require_locations(moved, program, selected, "Windows")

    def test_a_replacement_keeps_the_program_and_never_reuses_the_old_store(self):
        old = {role: str(self.root / "old" / role) for role in rehearse.ROLES}
        fresh = {**{role: str(self.root / "fresh" / role) for role in rehearse.ROLES}, "program": old["program"]}
        original, candidate = {"install_id": "a", "locations": old}, {"install_id": "a", "locations": fresh}
        rehearse.verify_replacement(original, candidate)
        for changed, message in (({"install_id": "b"}, "identity"),
                                 ({"locations": {**fresh, "program": str(self.root / "moved")}}, "program folder"),
                                 ({"locations": {**fresh, "state": old["state"]}}, "reused"),
                                 ({"locations": {**fresh, "cache": str(Path(old["data"]) / "nested")}}, "reused")):
            with self.subTest(changed=changed), self.assertRaisesRegex(ValueError, message):
                rehearse.verify_replacement(original, {**candidate, **changed})

    def rehearsal(self, *, foreign=False, replaced_store=None, refuse=False, reuse=False, after=None, elsewhere=None):
        """The whole run against a generated installation. No installer or service starts.

        `after(step, record)` may change the installation after a step. `elsewhere` redirects folders of the replacement.
        """
        name = f"journey-{len(list(self.root.glob('upgrade-*')))}"
        out, ident = self.root / ("upgrade-" + name), "c" * 32
        home = self.root / ("upgrade-earlier-" + name) if reuse else out
        old = rehearse.bases(home, "Windows")
        program, selected = home / "program", rehearse.bases(out / "replacement", "Windows")
        args = SimpleNamespace(**{**vars(self.args), "name": name, "foreign": foreign, "human_sid": None, "created_by": None,
                                  "remove_existing_program": None, "existing_program": None, "settings_baseline": None})
        current, calls = {}, []

        def install(version, folders):
            roots = rehearse.locations(version, ident, program, folders, "Windows")
            if folders is selected:
                roots.update(elsewhere or {})
            for path in roots.values():
                path.mkdir(parents=True, exist_ok=True)
            (roots["state"] / "service.sqlite3").write_bytes(version.encode())
            current.update(version=version, install_id=ident, executables={"airkctl": {}},
                           locations={role: str(path) for role, path in roots.items()})

        def run(argv, **options):
            done = command(argv)
            if after and calls:
                after(calls[-1], current)
            return done

        def command(argv):
            words = list(map(str, argv[1:]))
            if argv[0] == args.old:
                calls.append("install"); install("1.9.0", old)
            elif argv[0] == args.new:
                calls.append("replace")
                if refuse:
                    return SimpleNamespace(returncode=7)
                previous = Path(current["locations"]["state"]) / "service.sqlite3"
                install("1.10.0", selected)
                if replaced_store is not None:
                    previous.write_bytes(replaced_store)
            else:
                data = {"service": {"state": "running", "health": {"version": current["version"]}}}
                if words[-1] != "--json":
                    calls.append(words[-1]); return data
                calls.append(words[1])
                return {"schema": "airk.cli/1", "ok": True, "command": " ".join(words[:2]),
                        "data": {"catalog_revision": 1, "folders": []} if words[0] == "folder" else data}
            return SimpleNamespace(returncode=0)

        with patch.object(rehearse, "windows_probe"), patch.object(rehearse, "CANDIDATE_VERSION", "1.10.0"), \
             patch.object(rehearse, "read_install", side_effect=lambda _: json.loads(json.dumps(current))), \
             patch.object(rehearse, "verified_placed_file", return_value=program / "airk"):
            if reuse:
                install("1.9.0", old)
                args.created_by = "first"
            admitted = json.loads(json.dumps(current)) if reuse else None
            journey = rehearse.Journey(args, ("Windows", (args.old_sha256, args.new_sha256), dict(self.probe), admitted, out, {}))
            if after:
                after("preflight", current)
            journey.commands.run = run
            try:
                journey.run()
            finally:
                self.report = json.loads((out / "receipt.json").read_text(encoding="utf-8"))
                self.calls, self.run_name, self.installed = calls, name, current
        return calls, current

    def test_the_run_stops_and_keeps_the_predecessor_and_leaves_a_receipt_for_cleanup(self):
        calls, installed = self.rehearsal()
        self.assertEqual(calls, ["install", "status", "stop", "replace", "status", "list"])
        self.assertTrue(self.report["cases"]["program_replaced_with_fresh_storage"])
        self.assertEqual(self.report["cases"]["predecessor_store"], {"files": 2, "added": []})
        with patch.object(rehearse, "ARTIFACTS", self.root):
            run = next(self.root.glob("upgrade-journey-*")).name.removeprefix("upgrade-")
            rehearse.created_installation(run, installed, self.probe, "Windows")
        with self.assertRaisesRegex(ValueError, "service.sqlite3"):
            self.rehearsal(replaced_store=b"9.9.0")
        self.assertNotIn("program_replaced_with_fresh_storage", self.report["cases"])
        self.assertTrue(self.report["replaced"]["roots"])
        calls, _ = self.rehearsal(foreign=True, refuse=True)
        self.assertEqual(calls, ["install", "status", "stop", "replace"])
        self.assertEqual(self.report["cases"]["predecessor_store"]["added"], [])

    def test_a_predecessor_that_changed_since_it_was_admitted_is_not_touched(self):
        self.assertEqual(self.rehearsal(reuse=True)[0], ["status", "stop", "replace", "status", "list"])
        # Another installation of the same version now lies in the same program folder.
        for reuse, step, calls in ((True, "preflight", []), (True, "status", ["status", "stop"]),
                                   (True, "stop", ["status", "stop"]), (False, "stop", ["install", "status", "stop"])):
            def another(done, record):
                if done == step:
                    record["install_id"] = "d" * 32
            with self.subTest(reuse=reuse, step=step):
                with self.assertRaisesRegex(ValueError, "predecessor changed"):
                    self.rehearsal(reuse=reuse, after=another)
                self.assertEqual(self.calls, calls)
                self.assertNotIn("replaced", self.report)
                self.assertNotIn("observed_replacement", self.report)

    def test_a_replacement_that_was_not_verified_leaves_no_permission_for_cleanup(self):
        out = lambda: self.root / f"upgrade-journey-{len(list(self.root.glob('upgrade-*')))}"
        target = self.root / "real-target"
        for case in ("another folder", "a link"):
            with self.subTest(case=case):
                folder = out()
                if case == "another folder":
                    options, message = {"elsewhere": {"state": target}}, "folders that this run named"
                else:
                    def redirect(step, record):
                        if step == "stop":
                            self.link(folder / "replacement/data-home", target)
                    options, message = {"after": redirect}, "link in its path"
                with self.assertRaisesRegex(ValueError, message):
                    self.rehearsal(**options)
                self.assertEqual(self.calls, ["install", "status", "stop", "replace"])
                self.assertNotIn("replaced", self.report)
                self.assertEqual(self.report["observed_replacement"]["locations"], self.installed["locations"])
                args = SimpleNamespace(disposable="target", name=self.run_name, human_sid=None)
                with patch.object(rehearse, "ARTIFACTS", self.root), \
                     patch.object(rehearse.platform, "node", return_value="target"), \
                     patch.object(rehearse.platform, "system", return_value="Windows"), \
                     patch.object(rehearse, "windows_probe", return_value=self.probe), \
                     patch.object(rehearse, "read_install", return_value=self.installed), \
                     patch.object(rehearse, "native_purge") as purge, \
                     self.assertRaisesRegex(ValueError, "does not record this installation"):
                    rehearse.cleanup(args)
                purge.assert_not_called()

    def test_preflight_refuses_insufficient_space_and_reused_receipt(self):
        args = self.args
        args.disposable, args.name, args.min_free_bytes = "target", "repeat", 1024
        args.human_sid, args.existing_program = None, None
        with patch.object(rehearse, "ARTIFACTS", self.root), \
             patch.object(rehearse.platform, "system", return_value="Linux"), \
             patch.object(rehearse.platform, "machine", return_value="x86_64"), \
             patch.object(rehearse.platform, "node", return_value="target"), \
             patch.object(rehearse, "validate_packages", return_value=("a", "b")), \
             patch.object(rehearse, "unix_preflight", return_value=self.probe), \
             patch.object(rehearse.mac, "native_home", return_value=self.root), \
             patch.object(rehearse.shutil, "which", side_effect=lambda name: name if name == "git" else None), \
             patch.object(rehearse.shutil, "disk_usage", return_value=SimpleNamespace(free=1024)):
            with self.assertRaisesRegex(ValueError, "Insufficient"):
                rehearse.preflight(args)
            (self.root / "upgrade-repeat").mkdir()
            with self.assertRaisesRegex(ValueError, "already in use"):
                rehearse.preflight(args)

    def test_unverified_cleanup_refuses_before_running_any_command(self):
        folder = self.root / "upgrade-existing"
        folder.mkdir()
        roots = {role: str(folder / role) for role in rehearse.ROLES}
        installed = {"install_id": "a", "version": "1.9.0", "locations": roots}
        (folder / "receipt.json").write_text(json.dumps({
            "admitted_existing": True, "preflight": self.probe, "install_id": "a", "roots": roots}), encoding="utf-8")
        args = SimpleNamespace(disposable="target", name="existing", human_sid=None)
        with patch.object(rehearse, "ARTIFACTS", self.root), \
             patch.object(rehearse.platform, "node", return_value="target"), \
             patch.object(rehearse.platform, "system", return_value="Linux"), \
             patch.object(rehearse, "unix_preflight", return_value=self.probe), \
             patch.object(rehearse, "read_install", return_value=installed), \
             patch.object(rehearse.mac, "Commands") as commands:
            with self.assertRaisesRegex(ValueError, "operator-supplied"):
                rehearse.cleanup(args)
        commands.assert_not_called()

    def test_wsl2_requires_exact_distribution_and_nonroot_uid(self):
        sid = "S-1-5-21-1-2-3-1000"
        with patch.object(rehearse.platform, "release", return_value="6.6.87.2-microsoft-standard-WSL2"), \
             patch.dict(rehearse.os.environ, {"WSL_DISTRO_NAME": "Ubuntu"}), \
             patch.object(rehearse, "wsl_identity", return_value=sid + "/1000") as verify:
            self.assertEqual(rehearse.linux_identity("wsl", "Ubuntu", sid, 1000), sid + "/1000")
            verify.assert_called_once_with("Ubuntu", sid, 1000)
            for virt, distro, uid in (("wsl", None, 1000), ("wsl", "Ubuntu-24.04", 1000),
                                       ("wsl", "Ubuntu", 0), ("kvm", "Ubuntu", 1000)):
                with self.subTest(virt=virt, distro=distro, uid=uid), self.assertRaisesRegex(ValueError, "WSL 2"):
                    rehearse.linux_identity(virt, distro, sid, uid)

    def test_wsl_registration_must_match_host_sid_version_and_uid(self):
        sid = "S-1-5-21-1-2-3-1000"
        registration = {"name": "Ubuntu", "version": 2, "default_uid": 1000, "sid": sid}
        for key, wrong in (("name", "Other"), ("version", 1), ("default_uid", 0), ("sid", "other")):
            with self.subTest(key=key), patch.object(rehearse, "read_command", return_value=SimpleNamespace(
                    stdout=json.dumps(dict(registration, **{key: wrong})))):
                with self.assertRaisesRegex(ValueError, "did not match"):
                    rehearse.wsl_identity("Ubuntu", sid, 1000)
        with patch.object(rehearse, "read_command", return_value=SimpleNamespace(stdout=json.dumps(registration))):
            self.assertEqual(rehearse.wsl_identity("Ubuntu", sid, 1000), sid + "/1000")

    def test_purge_admits_only_named_record_and_supported_target(self):
        Path(self.probe["pointer"]).touch()
        installed = {"locations": {"program": str(self.root)}, "version": "1.9.7"}
        with patch.object(rehearse, "read_install", return_value=installed), \
             patch.object(rehearse, "created_installation") as receipt:
            self.assertEqual(rehearse.choose_install(self.probe, None, "Windows", self.root, "first"), installed)
            receipt.assert_called_once_with("first", installed, self.probe, "Windows")
            wsl = dict(self.probe, wsl_distro="Ubuntu")
            self.assertEqual(rehearse.choose_install(wsl, None, "Linux", self.root, "first"), installed)
            with self.assertRaisesRegex(ValueError, "exact recorded"):
                rehearse.choose_install(wsl, None, "Linux", self.root / "other", "first")
            with self.assertRaisesRegex(ValueError, "named WSL"):
                rehearse.choose_install(self.probe, None, "Linux", self.root, "first")
            with self.assertRaisesRegex(ValueError, "Mac Neo"):
                rehearse.choose_install(self.probe, None, "Darwin", self.root, "first")
            with self.assertRaisesRegex(ValueError, "either"):
                rehearse.choose_install(wsl, self.root, "Linux", self.root, "first")
        Path(self.probe["pointer"]).unlink()
        with self.assertRaisesRegex(ValueError, "recorded installation"):
            rehearse.choose_install(dict(self.probe, paths=["unrecorded"]), None, "Windows", self.root, "first")

    def settings_fixture(self, case):
        settings = self.root / "settings"
        settings.mkdir(exist_ok=True)
        file = settings / "agent.json"
        file.write_bytes(b"earlier settings")
        baseline_root = settings
        if case == "wrong run":
            baseline_root = self.root / "other-settings"
            baseline_root.mkdir(exist_ok=True)
        baseline = {"version": 1, "kind": "baseline", "root": guard.root_id(baseline_root),
                    "files": guard.capture(baseline_root, ["agent.json", "missing.json"], backup=True)}
        evidence = self.root / "agent-settings"
        report = evidence / "chosen"
        report.mkdir(parents=True, exist_ok=True)
        (report / "baseline.json").write_text(json.dumps(baseline), encoding="utf-8")
        if case == "changed file":
            file.write_bytes(b"changed")
        elif case == "appeared file":
            (settings / "missing.json").write_bytes(b"appeared")
        elif case == "missing root":
            settings = self.root / "absent-root"
        return evidence, [[str(settings), "chosen"]]

    def test_removal_preflight_refuses_wrong_or_stale_settings_baselines(self):
        args = self.args
        args.disposable, args.name, args.min_free_bytes = "target", "removal", 1024
        args.human_sid, args.existing_program, args.action = "S-1-5-21-1", None, "run"
        args.remove_existing_program, args.created_by = self.root / "program", "earlier"
        installed = {"version": "1.9.0", "install_id": "a" * 32, "installed_by": {"installer": "inno"},
                     "locations": {key: str(self.root) for key in rehearse.ROLES}}
        for case in ("wrong run", "missing root", "changed file", "appeared file"):
            with self.subTest(case=case), tempfile.TemporaryDirectory(dir=self.root) as sandbox:
                original = self.root
                self.root = Path(sandbox)
                try:
                    evidence, args.settings_baseline = self.settings_fixture(case)
                    with patch.object(rehearse, "ARTIFACTS", self.root), \
                         patch.object(guard, "EVIDENCE", evidence), \
                         patch.object(guard, "check_output"), patch.object(guard, "verify_identity"), \
                         patch.object(rehearse.platform, "system", return_value="Windows"), \
                         patch.object(rehearse.platform, "machine", return_value="AMD64"), \
                         patch.object(rehearse.platform, "node", return_value="target"), \
                         patch.object(rehearse, "validate_packages", return_value=("a", "b")), \
                         patch.object(rehearse, "choose_install", return_value=installed), \
                         patch.object(rehearse, "uninstall_command", return_value=["fixture"]), \
                         patch.object(rehearse, "windows_probe", return_value=dict(self.probe)), \
                         patch.object(rehearse.shutil, "which", return_value="fixture"), \
                         patch.object(rehearse.shutil, "disk_usage", return_value=SimpleNamespace(free=10**8)), \
                         patch.dict(os.environ, {"LOCALAPPDATA": sandbox, "TEMP": sandbox}):
                        with self.assertRaisesRegex(ValueError, "Settings baseline"):
                            rehearse.preflight(args)
                finally:
                    self.root = original

    @unittest.skipUnless(os.name == "nt", "Only Windows has the long path form.")
    def test_startup_receipt_accepts_the_long_form_of_its_own_folder_only(self):
        state, other = self.root / "state", self.root / "other"
        (state / "login").mkdir(parents=True)
        other.mkdir()
        identity = "airk-service-" + "a" * 32
        installed = {"locations": {"program": str(self.root / "program"), "state": str(state)}}
        def write(recorded):
            (state / "login" / "login-owner.json").write_text(
                json.dumps({"schema": 1, "id": identity, "data_root": recorded}), encoding="utf-8")
        for recorded in (str(state), "\\\\?\\" + str(state)):
            with self.subTest(recorded=recorded):
                write(recorded)
                self.assertEqual(rehearse.inno_installation_targets(installed)[1], identity)
        for recorded in (str(other), "\\\\?\\" + str(other), "\\\\?\\" + str(state) + " ", "\\\\.\\" + str(state),
                         "\\\\?\\UNC\\localhost\\" + str(state).replace(":", "$", 1)):
            with self.subTest(recorded=recorded), self.assertRaisesRegex(ValueError, "startup task ownership"):
                write(recorded)
                rehearse.inno_installation_targets(installed)
        gone = self.root / "removed"
        self.assertTrue(rehearse.same_recorded_path("\\\\?\\" + str(gone), gone))
        self.assertFalse(rehearse.same_recorded_path("\\\\?\\" + str(gone), other))

    def test_removal_rechecks_settings_after_preflight_and_before_launch(self):
        evidence, baselines = self.settings_fixture("current")
        folder = Path(baselines[0][0])
        root = self.root / "second-settings"
        root.mkdir()
        second = evidence / "second"
        second.mkdir()
        (second / "baseline.json").write_text(json.dumps({
            "version": 1, "kind": "baseline", "root": guard.root_id(root),
            "files": guard.capture(root, ["absent.json"], backup=True),
        }), encoding="utf-8")
        baselines.append([str(root), "second"])
        command = SimpleNamespace(run=lambda *args, **kwargs: self.fail("Removal was launched"))
        with patch.object(guard, "EVIDENCE", evidence), patch.object(guard, "check_output"), \
             patch.object(guard, "verify_identity"), \
             patch.object(rehearse, "uninstall_command", return_value=["fixture"]):
            rehearse.verify_settings_baselines(baselines, None)
            (folder / "agent.json").write_bytes(b"changed after the first verification")
            with self.assertRaisesRegex(ValueError, "Settings baseline"):
                rehearse.native_purge("Linux", {"installed_by": {"installer": "install_sh"}},
                                      self.root / "pointer", command,
                                      self.root / "uninstall.log", baselines, None)

    def test_native_uninstall_uses_the_private_receipt_command(self):
        for system, kind, relative, version in (
            ("Linux", "install_sh", "bin/airk", "1.9.0"),
            ("Darwin", "dmg", "AIRK.app/Contents/MacOS/airk", "1.9.202"),
        ):
            with self.subTest(system=system, version=version):
                cli = self.root / relative
                cli.parent.mkdir(parents=True)
                cli.write_bytes(b"verified fixture CLI")
                installed = {
                    "version": version,
                    "locations": {"program": self.root},
                    "installed_by": {"installer": kind},
                    "executables": {"airkctl": {"path": relative, "bytes": cli.stat().st_size,
                                              "sha256": rehearse.digest(cli)}},
                }
                argv = rehearse.uninstall_command(system, installed, self.root / "uninstall.log")
                self.assertEqual(argv, [cli, "service", "uninstall", "--yes",
                                        "--purge-indexes", "--output", "json"])

    def test_portable_registration_cannot_launch_rehearsal_uninstall(self):
        installed = {"locations": {"program": self.root / "portable"},
                     "installed_by": {"installer": "portable"}}
        for system in ("Windows", "Linux"):
            with self.subTest(system=system), self.assertRaisesRegex(ValueError, "Portable registrations are retired"):
                rehearse.uninstall_command(system, installed, self.root / "uninstall.log")

    def test_cleanup_removes_only_the_recorded_unchanged_foreign_marker(self):
        folder = self.root / "upgrade-fixture"
        program = folder / "program"
        program.mkdir(parents=True)
        marker = program / rehearse.FOREIGN
        pointer = self.root / "AIRK" / "install-pointer" / "current.json"
        probe = {"identity": "fixture", "pointer": str(pointer)}
        args = SimpleNamespace(disposable="fixture", name="fixture", human_sid=None, settings_baseline=[])
        installed = {"install_id": "fixture", "version": "1.9.0", "locations": self.folders("fixture"),
                     "installed_by": {"installer": "inno"}}
        other = program / "unlisted.txt"
        other.write_bytes(b"leave in place")
        for case in ("matching", "changed identity", "changed bytes", "bad baseline"):
            with self.subTest(case=case):
                marker.write_bytes(b"rehearsal marker")
                entry = marker.stat()
                saved = {"identity": [entry.st_dev, entry.st_ino], "sha256": rehearse.digest(marker)}
                if case == "changed identity":
                    replacement = program / "replacement"
                    replacement.write_bytes(marker.read_bytes())
                    os.replace(replacement, marker)
                elif case == "changed bytes":
                    marker.write_bytes(b"edited")
                (folder / "receipt.json").write_text(json.dumps({
                    "admitted_existing": False, "preflight": probe, "install_id": "fixture",
                    "roots": installed["locations"], "foreign": saved, "mounts": [],
                }), encoding="utf-8")

                def verify(*args):
                    self.assertTrue(marker.is_file())
                    if case == "bad baseline":
                        raise ValueError("Settings baseline refused")

                def launch(*args, **kwargs):
                    self.assertFalse(marker.exists())
                    self.assertTrue(other.exists())
                    return SimpleNamespace(returncode=0)

                commands = SimpleNamespace(run=launch, retain=lambda: None)
                with patch.object(rehearse, "ARTIFACTS", self.root), \
                     patch.object(rehearse.platform, "node", return_value="fixture"), \
                     patch.object(rehearse.platform, "system", return_value="Windows"), \
                     patch.object(rehearse, "windows_probe", return_value=probe), \
                     patch.object(rehearse, "read_install", return_value=installed), \
                     patch.object(rehearse.mac, "Commands", return_value=commands), \
                     patch.object(rehearse, "uninstall_command", return_value=["fixture"]), \
                     patch.object(rehearse, "verify_settings_baselines", side_effect=verify), \
                     patch.object(rehearse, "inno_recovery_folders", return_value=set()), \
                     patch.object(rehearse, "inno_installation_targets", return_value=(program, None, None)), \
                     patch.object(rehearse, "windows_removal_probe", return_value=dict.fromkeys(
                         ("program", "startup_task", "user_path", "shortcut", "installed_app"), False)), \
                     patch.object(rehearse, "await_inno_removal", return_value={"wrapper_result": "fixture"}) as wait:
                    if case == "matching":
                        rehearse.cleanup(args)
                        wait.assert_called_once()
                    else:
                        reason = "Settings baseline" if case == "bad baseline" else "Foreign canary changed"
                        with self.assertRaisesRegex(ValueError, reason):
                            rehearse.cleanup(args)
                        self.assertTrue(marker.is_file())
                        wait.assert_not_called()
                    self.assertEqual(other.read_bytes(), b"leave in place")

    def test_inno_launcher_waits_for_its_terminal_result_and_checks_teardown(self):
        operation_id = "d" * 32
        await_result = rehearse.await_inno_removal
        clear = dict.fromkeys(("program", "startup_task", "user_path", "shortcut", "installed_app"), False)
        for phase in ("absent", "pending", "failed", "stale", "complete", "pending then complete",
                      "stale native", "shortcut left"):
            with self.subTest(phase=phase):
                local = self.root / phase
                pointer = local / "AIRK" / "install-pointer" / "current.json"
                pointer.parent.mkdir(parents=True)
                locations = {role: str(local / role) for role in ("program", "data", "state", "cache", "logs")}
                installed = {"locations": locations, "installed_by": {"installer": "inno"}}
                operation = {"schema": "airk-setup-operation/1", "requested_by": "inno",
                             "operation_id": operation_id, "kind": "uninstall", "locations": locations,
                             "options": {"delete_indexes": "purge"}}
                raw = json.dumps(operation).encode("utf-8") + b"\n"
                sha = hashlib.sha256(raw).hexdigest()
                native_sha = "e" * 64 if phase == "stale native" else sha
                complete = f"complete\noperation_sha256={sha}\n"
                pending = f"native-complete-wrapper-removal-pending\noperation_sha256={sha}\n"
                outcome_text = {"absent": None, "pending": pending, "pending then complete": pending,
                                "failed": "failed\nfixture failure\n",
                                "stale": f"complete\noperation_sha256={'0' * 64}\n"}
                recovery = local / ("airk-setup-recovery-" + "c" * 32)
                request = recovery / ("airk-setup-" + operation_id) / "operation-request.json"
                outcome = recovery / "wrapper-outcome.txt"
                old = local / ("airk-setup-recovery-" + "b" * 32)
                prior = old / request.parent.name
                prior.mkdir(parents=True)
                (prior / request.name).write_bytes(raw)
                (old / outcome.name).write_text(complete, encoding="utf-8")
                tick = 0

                def launch(command, **kwargs):
                    self.assertEqual(command, ["inno fixture"])
                    request.parent.mkdir(parents=True)
                    request.write_bytes(raw)
                    receipt = Path(locations["state"]) / "setup" / (operation_id + ".json")
                    receipt.parent.mkdir(parents=True)
                    receipt.write_text(json.dumps({"operation_id": operation_id, "kind": "uninstall",
                                                   "closed": True, "failure": None,
                                                   "operation_sha256": native_sha}), encoding="utf-8")
                    pointer.with_name("active-setup.json").write_text(json.dumps({
                        "schema": "airk-active-setup/1", "stage": "settled", "operation": operation,
                        "operation_sha256": native_sha,
                    }), encoding="utf-8")
                    text = outcome_text.get(phase, complete)
                    if text is not None:
                        outcome.write_text(text, encoding="utf-8")
                    return SimpleNamespace(returncode=0)

                def wait(seconds):
                    nonlocal tick
                    tick += seconds
                    if phase == "pending then complete":
                        outcome.write_text(complete, encoding="utf-8")

                def observe(*args):
                    return await_result(*args, timeout=0.1, clock=lambda: tick, wait=wait)

                def purge():
                    return rehearse.native_purge("Windows", installed, pointer, SimpleNamespace(run=launch),
                                                 local / "uninstall.log", [], "fixture-sid")

                left = dict(clear, shortcut=phase == "shortcut left")
                with patch.object(rehearse, "uninstall_command", return_value=["inno fixture"]), \
                     patch.object(rehearse, "verify_settings_baselines"), \
                     patch.object(rehearse, "await_inno_removal", side_effect=observe), \
                     patch.object(rehearse, "windows_removal_probe", return_value=left) as probe:
                    if phase in ("complete", "pending then complete"):
                        result = purge()
                        self.assertEqual(result["operation_sha256"], sha)
                        self.assertEqual(result["wrapper_result"], str(outcome))
                        self.assertEqual(result["remaining"], clear)
                        probe.assert_called_once_with("fixture-sid", Path(locations["program"]), None, None)
                    else:
                        reason = {"failed": "removal failed", "stale": "stale operation",
                                  "stale native": "No matching settled native receipt",
                                  "shortcut left": "Teardown observations"}.get(phase, "deadline")
                        with self.assertRaisesRegex(ValueError, reason) as caught:
                            purge()
                        status = "failed" if phase == "failed" else "not confirmed"
                        self.assertEqual(rehearse.unconfirmed_removal(caught.exception)["status"], status)
                        self.assertEqual(probe.call_count, int(phase == "shortcut left"))
                self.assertTrue(request.exists())
                if phase in ("pending then complete", "absent", "pending"):
                    self.assertGreater(tick, 0)

    def test_native_async_purge_requires_closed_matching_receipt_and_absent_pointer(self):
        operation = "b" * 32
        folder = self.root / "setup"
        folder.mkdir()
        receipt = folder / (operation + ".json")
        pending = {"started": True, "operation_id": operation, "receipt": str(receipt),
                   "kind": "uninstall", "delete_indexes": "purge"}
        installed = {"locations": {"state": str(self.root)}}
        document = {"operation_id": operation, "kind": "uninstall", "closed": True, "failure": None}
        receipt.write_text(json.dumps(document), encoding="utf-8")
        pointer = Path(self.probe["pointer"])
        self.assertEqual(rehearse.await_removal(pending, installed, pointer)["operation_id"], operation)
        receipt.write_text(json.dumps(dict(document, failure={"code": "refused"})), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "closed with failure"):
            rehearse.await_removal(pending, installed, pointer)
        with self.assertRaisesRegex(ValueError, "outside"):
            rehearse.await_removal(dict(pending, receipt=str(self.root / "another.json")), installed, pointer)

    @unittest.skipUnless(os.name == "nt", "The roaming profile is Windows only.")
    def test_settled_purge_admits_only_an_empty_roaming_folder(self):
        local, roaming = self.root / "Local" / "AIRK", self.root / "Roaming" / "AIRK"
        pointer, state = local / "install-pointer" / "current.json", self.root / "state"
        (state / "setup").mkdir(parents=True)
        pointer.parent.mkdir(parents=True)
        (roaming / "airk" / "services").mkdir(parents=True)
        operation = {"operation_id": "a" * 32, "kind": "uninstall", "options": {"delete_indexes": "purge"},
                     "locations": {"state": str(state)}}
        pointer.with_name("active-setup.json").write_text(json.dumps({
            "schema": "airk-active-setup/1", "stage": "settled", "operation": operation,
            "operation_sha256": "b" * 64}), encoding="utf-8")
        (state / "setup" / ("a" * 32 + ".json")).write_text(json.dumps({
            "operation_id": "a" * 32, "kind": "uninstall", "operation_sha256": "b" * 64,
            "closed": True, "failure": None}), encoding="utf-8")
        other = self.root / "Roaming" / "Other"
        other.mkdir()
        with patch.dict(os.environ, {"APPDATA": str(self.root / "Roaming")}):
            self.assertTrue(rehearse.settled_purge(pointer, [str(state), str(roaming)]))
            self.assertFalse(rehearse.settled_purge(pointer, [str(other)]))
            (roaming / "airk" / "services" / "registry.json").write_bytes(b"{}")
            self.assertFalse(rehearse.settled_purge(pointer, [str(roaming)]))
            (roaming / "airk" / "services" / "registry.json").unlink()
            pointer.with_name("active-setup.json").unlink()
            self.assertFalse(rehearse.settled_purge(pointer, [str(roaming)]))

    def test_wrong_host_refuses_before_package_and_os_probes(self):
        self.args.disposable = "another-target"
        with patch.object(rehearse.platform, "system", return_value="Windows"), \
             patch.object(rehearse.platform, "machine", return_value="AMD64"), \
             patch.object(rehearse.platform, "node", return_value="current-target"), \
             patch.object(rehearse, "validate_packages") as verify:
            with self.assertRaisesRegex(ValueError, "disposable"):
                rehearse.preflight(self.args)
        verify.assert_not_called()


if __name__ == "__main__":
    unittest.main()
