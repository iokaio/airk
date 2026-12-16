# SPDX-License-Identifier: Apache-2.0
"""Generated installer processes for the Unix checkpoint controller."""

import hashlib
import json
import os
from pathlib import Path
import signal
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/upgrade-rehearsal"))
import fault_controller as controller

NEW = "2" * 32
ORIGINAL = "1" * 32
INSTALL = "3" * 32
STAND_IN = r"""
import hashlib
import json
from pathlib import Path
import signal
import subprocess
import sys

case, path, version = sys.argv[1:]
folder = Path(path)
roots = {name: str(folder / name) for name in ('program', 'state', 'data', 'cache', 'logs')}
operation = dict(schema='airk-setup-operation/1', kind='upgrade', operation_id='2'*32, locations=roots)
active = folder / 'active-setup.json'

def write(path, document):
    pending = path.with_suffix('.writing')
    pending.write_text(json.dumps(document), encoding='utf-8')
    pending.replace(path)

def record_owner():
    write(active, dict(schema='airk-active-setup/1', operation=operation, operation_sha256='4'*64))

print('generated installer output', flush=True)
if case == 'miss':
    sys.exit(0)
if case == 'deadline':
    signal.pause()
if case == 'orphan':
    code = "import os, signal; print('child ready', os.getpid(), flush=True); signal.pause()"
    subprocess.Popen([sys.executable, '-B', '-c', code])
    sys.exit(0)
if case == 'before-record':
    stage = Path(roots['program']) / ('.airk-replacement-' + operation['operation_id'] + '.partial')
    stage.mkdir()
    write(stage / 'operation-request.json', operation)
elif case == 'after-record':
    record_owner()
elif case == 'start-failure':
    endpoint = Path(roots['state']) / 'control/http-1/endpoint.json'
    assert endpoint.is_dir()
    record_owner()
    record = Path(roots['program']) / 'install-record.json'
    write(record, {'schema': 'airk-install-record/2', 'locations': roots, 'version':version,
                   'install_id':'3'*32, 'installed_by': {'operation_id':'2'*32}})
    write(folder / 'current.json',
          dict(program=roots['program'], install_id='3'*32, version=version, record=record.name,
               record_sha256=hashlib.sha256(record.read_bytes()).hexdigest()))
    write(Path(roots['state']) / 'setup' / ('2'*32 + '.json'),
          dict(schema='airk-setup-receipt/1', operation_id='2'*32, operation_sha256='4'*64,
               closed=True, failure=dict(code='service_not_healthy')))
    print('startup refused', flush=True)
    sys.exit(7)
signal.pause()
"""


@unittest.skipUnless(os.name == "posix", "real process groups require Unix")
class FaultControllerTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory(dir=ROOT / "artifacts")
        self.addCleanup(scratch.cleanup)
        self.folder = Path(scratch.name).resolve()
        self.candidate = json.loads((ROOT / "packages/vscode/package.json").read_text(encoding="utf-8"))["version"]
        self.roots = {role: str(self.folder / role) for role in controller.rehearse.ROLES}
        for path in self.roots.values():
            Path(path).mkdir(mode=0o700)
        self.pointer = self.folder / "current.json"
        self.pointer.write_text(json.dumps({"install_id": INSTALL}), encoding="utf-8")
        self.active = self.folder / "active-setup.json"
        original = {"schema": "airk-active-setup/1", "operation": {"operation_id": ORIGINAL}}
        self.active.write_text(json.dumps(original), encoding="utf-8")
        self.endpoint = Path(self.roots["state"]) / "control/http-1/endpoint.json"
        self.endpoint.parent.mkdir(parents=True)
        self.endpoint.write_bytes(b"preserved generated descriptor")
        (Path(self.roots["state"]) / "setup").mkdir()

    def issued(self, case, child_case=None):
        return {"case": case, "argv": [sys.executable, "-B", "-c", STAND_IN, child_case or case,
                                        str(self.folder), self.candidate],
                "active_sha256": controller.sha(self.active.read_bytes()),
                "pointer_sha256": controller.sha(self.pointer.read_bytes())}

    def run_case(self, expected, child_case=None, timeout=8):
        instruction = self.issued(expected, child_case)
        with patch.object(controller, "admit", return_value=(instruction, self.pointer, self.roots)), \
             patch.object(controller.rehearse, "digest", side_effect=lambda path: hashlib.sha256(path.read_bytes()).hexdigest()):
            result = controller.execute(self.folder / "checkpoint-command.json", "generated-host", timeout)
        self.assertEqual(json.loads((self.folder / "checkpoint.log").read_bytes()), result)
        self.assertIn("generated installer output", result["output"])
        self.assertTrue(result["settled"])
        return result

    def test_stops_after_bound_stage_and_before_active_owner(self):
        result = self.run_case("before-record")
        self.assertEqual(result["status"], "observed")
        self.assertEqual(result["exit_code"], -signal.SIGKILL)
        self.assertEqual(result["observation"]["stage"], ".airk-replacement-" + NEW + ".partial")

    def test_stops_at_new_active_owner(self):
        result = self.run_case("after-record")
        self.assertEqual(result["status"], "observed")
        self.assertEqual(result["observation"]["operation_id"], NEW)

    def test_captures_native_start_failure_and_restores_endpoint(self):
        result = self.run_case("start-failure")
        self.assertEqual(result["exit_code"], 7)
        self.assertEqual(result["status"], "observed")
        self.assertTrue(result["fault"]["restored"])
        self.assertEqual(self.endpoint.read_bytes(), b"preserved generated descriptor")
        self.assertFalse(self.endpoint.with_name("endpoint.json.airk-rehearsal-original").exists())

    def test_another_version_does_not_prove_candidate_start_failure(self):
        self.candidate = "1.9.0"
        result = self.run_case("start-failure")
        self.assertEqual(result["status"], "inconclusive")
        self.assertTrue(result["fault"]["restored"])

    def test_missed_boundary_is_inconclusive(self):
        result = self.run_case("after-record", "miss")
        self.assertEqual(result["exit_code"], 0)
        self.assertEqual(result["status"], "inconclusive")

    def test_deadline_is_inconclusive_and_settles_group(self):
        result = self.run_case("after-record", "deadline", timeout=1)
        self.assertEqual(result["exit_code"], -signal.SIGKILL)
        self.assertEqual(result["reason"], "checkpoint deadline elapsed")
        self.assertEqual(result["status"], "inconclusive")

    def test_terminates_child_that_outlives_installer(self):
        # Keep the parent until the child reports that its signal handler is
        # ready. The parent then exits while the child stays in the group.
        installer = r"""
import subprocess, sys
child = subprocess.Popen([sys.executable, '-c',
    'import os, signal; print(os.getpid(), flush=True); signal.pause()'], stdout=subprocess.PIPE)
print(child.stdout.readline().decode().strip(), flush=True)
"""
        result = controller.run_group([sys.executable, "-B", "-c", installer], self.folder, 8)
        child_pid = int(result["output"].strip())
        self.assertTrue(result["settled"])
        self.assertEqual(result["exit_code"], 0)
        self.assertIsNone(result["boundary"])
        state = subprocess_status(child_pid)
        self.assertTrue(not state or state.startswith("Z"), state)


def subprocess_status(pid):
    import subprocess

    return subprocess.run(["/bin/ps", "-p", str(pid), "-o", "stat="],
                          capture_output=True, text=True, timeout=2).stdout.strip()


class CheckpointAdmissionTests(unittest.TestCase):
    def test_wrong_host_and_outside_receipt_refuse_before_launch(self):
        path = ROOT / "artifacts" / "not-a-receipt" / "checkpoint-command.json"
        with patch.object(controller.platform, "system", return_value="Linux"), \
             patch.object(controller.platform, "node", return_value="expected"), \
             patch.object(controller.subprocess, "Popen") as launch:
            with self.assertRaisesRegex(ValueError, "exact named"):
                controller.execute(path, "wrong-host", 5)
            with self.assertRaisesRegex(ValueError, "belong to a rehearsal"):
                controller.execute(path, "expected", 5)
        launch.assert_not_called()


    def test_refuses_modified_command_and_cross_distribution_receipt(self):
        with tempfile.TemporaryDirectory(dir=ROOT / "artifacts") as scratch:
            artifacts = Path(scratch).resolve()
            folder = artifacts / "upgrade-test"
            folder.mkdir()
            command = folder / "checkpoint-command.json"
            document = {"schema": "airk-rehearsal-checkpoint/1", "case": "before-record",
                        "host": "host", "wsl_distro": "Ubuntu"}
            command.write_text(json.dumps(document), encoding="utf-8")
            path = folder / "receipt.json"
            receipt = {"checkpoint_command_sha256": "wrong", "admitted_existing": False,
                       "preflight": {"identity": "owner", "wsl_distro": "Other", "pointer": "pointer"}}
            path.write_text(json.dumps(receipt), encoding="utf-8")
            with patch.object(controller.platform, "system", return_value="Linux"), \
                 patch.object(controller.platform, "node", return_value="host"), \
                 patch.object(controller.rehearse, "ARTIFACTS", artifacts), \
                 patch.object(controller, "owned_dir"), \
                 patch.object(controller, "read_record", side_effect=Path.read_bytes), \
                 patch.object(controller.rehearse, "unix_preflight",
                              return_value={"identity": "owner", "wsl_distro": "Ubuntu", "pointer": "pointer"}), \
                 patch.object(controller.subprocess, "Popen") as launch:
                with self.assertRaisesRegex(ValueError, "unbound"):
                    controller.execute(command, "host", 5)
                receipt["checkpoint_command_sha256"] = controller.sha(command.read_bytes())
                path.write_text(json.dumps(receipt), encoding="utf-8")
                with self.assertRaisesRegex(ValueError, "distribution"):
                    controller.execute(command, "host", 5)
            launch.assert_not_called()


if __name__ == "__main__":
    unittest.main()
