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
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory(dir=ROOT / "artifacts"))).resolve()
        self.args = SimpleNamespace(old=self.root / "old.exe", new=self.root / "new.exe",
                                    old_sha256=hashlib.sha256(b"old").hexdigest(),
                                    new_sha256=hashlib.sha256(b"new").hexdigest())
        self.args.old.write_bytes(b"old")
        self.args.new.write_bytes(b"new")
        self.probe = dict(pointer=str(self.root / "current.json"), paths=[], jobs=[], processes=[], commands=[])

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
        self.assertIsNone(rehearse.choose_install(self.probe, None))
        for key in ("paths", "jobs", "processes", "commands"):
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "Existing AIRK"):
                rehearse.choose_install(dict(self.probe, **{key: ["occupied"]}), None)

    def test_refuses_unknown_or_wrong_explicit_install(self):
        with self.assertRaisesRegex(ValueError, "does not exist"):
            rehearse.choose_install(self.probe, self.root)
        Path(self.probe["pointer"]).touch()
        with patch.object(rehearse, "read_install", return_value={
                "locations": {"program": str(self.root)}, "version": "1.9.0"}):
            self.assertIsNotNone(rehearse.choose_install(self.probe, self.root))
            with self.assertRaisesRegex(ValueError, "exact recorded"):
                rehearse.choose_install(self.probe, self.root / "other")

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

    def test_windows_uses_container_roots_for_data_and_cache(self):
        roots = rehearse.locations(self.root / "program", self.root, "Windows")
        self.assertEqual(roots["data"], self.root / "data-home/data/indexes")
        command = rehearse.install_command("Windows", self.args.new, roots, self.root / "upgrade.log")
        self.assertIn(f"/DATA={self.root / 'data-home'}", command)
        self.assertIn(f"/CACHE={self.root / 'cache-home'}", command)
        self.assertNotIn("/ACKNOWLEDGE-RESET=1", command)

    def test_fixture_checks_installed_storage_before_applying_draft(self):
        # Purge refuses even a run-owned index if its registration is outside
        # the installation's data root. The source must stay outside that root.
        for case, relative in (("windows", "data-home/data/indexes"), ("unix", "data"),
                               ("external", "data"), ("redirected", "data")):
            with self.subTest(case=case):
                out = self.root / case
                data = out / relative
                data.mkdir(parents=True)
                source = out / "source"
                registered = out / "index" if case == "external" else data
                origin = data if case == "redirected" else source
                request = {"registration": {"root": str(origin), "data_root": str(registered)},
                           "sources": [{"canonical_path": str(origin)}]}
                draft = {"draft": {"request": request}, "request_digest": "reviewed"}
                calls = []

                def native(cli, *args):
                    calls.append(args)
                    if args[:2] == ("library", "setup"):
                        self.assertNotIn("--data-dir", args)
                        self.assertEqual(args[args.index("--root") + 1], source)
                        return draft
                    if args[:2] == ("library", "setup-apply"):
                        self.assertEqual(json.loads(args[-1].read_bytes()), draft)
                        return {"receipt": {"stage": "ready", "request_digest": "reviewed", "index_id": "fixture"}}
                    self.assertEqual(args, ("index", "watch", "off", "--index", "fixture"))

                journey = SimpleNamespace(out=out, report={"roots": {"data": str(data)}}, native=native,
                                          commands=SimpleNamespace(run=lambda args: None))
                with patch("builtins.input", return_value="note"), patch("builtins.print"):
                    if case in ("external", "redirected"):
                        with self.assertRaisesRegex(ValueError, "Native draft differs"):
                            rehearse.Journey.fixture(journey, "airk")
                        self.assertEqual(len(calls), 1)
                    else:
                        self.assertEqual(rehearse.Journey.fixture(journey, "airk"), ("fixture", "note"))
                        self.assertEqual(len(calls), 3)
                self.assertFalse((out / "index").exists())
                self.assertTrue((source / "witness.md").is_file())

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
        (folder / "receipt.json").write_text('{"admitted_existing": true}', encoding="utf-8")
        args = SimpleNamespace(disposable="target", name="existing", human_sid=None)
        with patch.object(rehearse, "ARTIFACTS", self.root), \
             patch.object(rehearse.platform, "node", return_value="target"), \
             patch.object(rehearse.platform, "system", return_value="Linux"), \
             patch.object(rehearse, "unix_preflight", return_value=self.probe), \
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
        with patch.object(rehearse, "read_install", return_value=installed):
            self.assertEqual(rehearse.choose_install(self.probe, None, "Windows", self.root), installed)
            wsl = dict(self.probe, wsl_distro="Ubuntu")
            self.assertEqual(rehearse.choose_install(wsl, None, "Linux", self.root), installed)
            with self.assertRaisesRegex(ValueError, "exact recorded"):
                rehearse.choose_install(wsl, None, "Linux", self.root / "other")
            with self.assertRaisesRegex(ValueError, "named WSL"):
                rehearse.choose_install(self.probe, None, "Linux", self.root)
            with self.assertRaisesRegex(ValueError, "Mac Neo"):
                rehearse.choose_install(self.probe, None, "Darwin", self.root)
            with self.assertRaisesRegex(ValueError, "either"):
                rehearse.choose_install(wsl, self.root, "Linux", self.root)
        Path(self.probe["pointer"]).unlink()
        with self.assertRaisesRegex(ValueError, "recorded installation"):
            rehearse.choose_install(dict(self.probe, paths=["unrecorded"]), None, "Windows", self.root)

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
        args.remove_existing_program = self.root / "program"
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
                rehearse.native_purge("Windows", {"installed_by": {"installer": "portable"}},
                                      self.root / "pointer", command,
                                      self.root / "uninstall.log", baselines, None)

    def test_cleanup_removes_only_the_recorded_unchanged_foreign_marker(self):
        folder = self.root / "upgrade-fixture"
        program = folder / "program"
        program.mkdir(parents=True)
        marker = program / rehearse.FOREIGN
        pointer = self.root / "pointer"
        probe = {"identity": "fixture", "pointer": str(pointer)}
        args = SimpleNamespace(disposable="fixture", name="fixture", human_sid=None, settings_baseline=[])
        installed = {"install_id": "fixture", "locations": {"program": str(program)},
                     "installed_by": {"installer": "portable"}}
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
                    return {"pending": True}

                commands = SimpleNamespace(run=launch, retain=lambda: None)
                with patch.object(rehearse, "ARTIFACTS", self.root), \
                     patch.object(rehearse.platform, "node", return_value="fixture"), \
                     patch.object(rehearse.platform, "system", return_value="Windows"), \
                     patch.object(rehearse, "windows_probe", return_value=probe), \
                     patch.object(rehearse, "read_install", return_value=installed), \
                     patch.object(rehearse.mac, "Commands", return_value=commands), \
                     patch.object(rehearse, "uninstall_command", return_value=["fixture"]), \
                     patch.object(rehearse, "verify_settings_baselines", side_effect=verify), \
                     patch.object(rehearse, "await_removal", return_value={}) as wait:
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
