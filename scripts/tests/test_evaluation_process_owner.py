# SPDX-License-Identifier: Apache-2.0
"""Regression for Darwin zombie-only killpg EPERM; no compiler/native build."""
import contextlib
import importlib.util
import os
import sys
from pathlib import Path
import tempfile
import types
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location("unix_owner", Path(__file__).parents[1] / "arbiter-answer-eval/process_owner.py")
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)


class EvaluationOwnerTests(unittest.TestCase):
    def test_invalid_deadlines_are_refused_before_launch(self):
        invalid = (0, -1, float("nan"), float("inf"), True, "19200", None, 21600.001)
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            for value in invalid:
                with self.subTest(value=value), self.assertRaises(ValueError):
                    MODULE.run_evaluation_fixture([sys.executable], root, root / "child.log", value)
            self.assertFalse((root / "child.log").exists())

    def test_named_evaluation_uses_actual_owned_child_exit_log_and_cleanup(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            result = MODULE.run_evaluation_fixture(
                [sys.executable, "-c", "print('private evaluation observer'); raise SystemExit(7)"],
                root, root / "evaluation.log", 19200)
            self.assertEqual(result["exit_code"], 7)
            self.assertFalse(result["timed_out"])
            self.assertTrue(result["owned_descendants_settled"], result.get("cleanup_errors", result.get("cleanup_refusal")))
            self.assertIn("private evaluation observer", (root / "evaluation.log").read_text())
            if os.name == "nt":
                self.assertFalse(result["parent_assigned_to_job"])
                self.assertTrue(result["child_assigned_before_resume"])


class UnixOwnerTests(unittest.TestCase):
    def test_exact_zombie_batch_is_one_bounded_read_and_rejects_crossed_or_missing_rows(self):
        valid = b"42 40 501 Z<s\n43 40 501 ZN\n"
        with patch.object(MODULE.os, "getuid", return_value=501, create=True), patch.object(MODULE.time, "monotonic", return_value=10):
            for output, accepted in ((valid, True), (b"42 41 501 Z\n43 40 501 Z\n", False),
                                     (b"42 40 502 Z\n43 40 501 Z\n", False), (b"42 40 501 S\n43 40 501 Z\n", False),
                                     (b"42 40 501 Z?\n43 40 501 Z\n", False),
                                     (b"42 40 501 Z\n", False), (b"42 40 501 Z\n42 40 501 Z\n", False)):
                result = types.SimpleNamespace(returncode=0, stdout=output, stderr=b"")
                with patch.object(MODULE.subprocess, "run", return_value=result) as invoke:
                    if accepted:
                        self.assertEqual(len(MODULE.darwin_zombie_members([42, 43], 40, 11)), 2)
                        self.assertEqual(invoke.call_args.args[0], ["/bin/ps", "-ww", "-p", "42,43",
                                                                   "-o", "pid=", "-o", "pgid=", "-o", "uid=", "-o", "stat="])
                        self.assertEqual(invoke.call_args.kwargs["timeout"], 1)
                    else:
                        with self.assertRaises(ValueError):
                            MODULE.darwin_zombie_members([42, 43], 40, 11)
            with patch.object(MODULE.subprocess, "run") as invoke:
                with self.assertRaises(ValueError):
                    MODULE.darwin_zombie_members([42], 40, 9)
                invoke.assert_not_called()

    def run_fixture(self, census):
        signals = []
        process = types.SimpleNamespace(pid=4242, wait=lambda timeout: 0)
        def signal(group, value):
            self.assertEqual(group, process.pid)
            signals.append(value)
            if value == 0:
                raise ProcessLookupError()
        with contextlib.ExitStack() as stack:
            for name, value in {"waitid": lambda *args: types.SimpleNamespace(si_pid=4242, si_code=1, si_status=0),
                                "P_PID": 1, "WEXITED": 4, "WNOHANG": 1, "WNOWAIT": 16, "killpg": signal}.items():
                stack.enter_context(patch.object(MODULE.os, name, value, create=True))
            stack.enter_context(patch.object(MODULE.sys, "platform", "darwin"))
            stack.enter_context(patch.object(MODULE.signal, "SIGKILL", 9, create=True))
            stack.enter_context(patch.object(MODULE.subprocess, "Popen", return_value=process))
            stack.enter_context(patch.object(MODULE, "darwin_group_members", side_effect=census))
            stack.enter_context(patch.object(MODULE.time, "sleep"))
            with tempfile.TemporaryFile() as output:
                result = MODULE.run_unix_owned(["owned-child"], ".", output, 10, None)
        return result, signals

    def test_zombie_only_group_is_reaped_without_blind_signal(self):
        result, signals = self.run_fixture([[{"pid": 4242, "status": 5}]])
        self.assertEqual(signals, [0])
        self.assertTrue(result["owned_descendants_settled"])
        self.assertEqual(result["observed_exit"]["status"], 0)
        self.assertEqual(result["exit_code"], 0)
        self.assertFalse(result["owned_group_signaled"])

    def test_denied_census_retains_exit_but_cannot_claim_settlement(self):
        result, signals = self.run_fixture([PermissionError("denied native census")])
        self.assertEqual(signals, [0])
        self.assertFalse(result["owned_descendants_settled"])
        self.assertEqual(result["exit_code"], 0)
        self.assertEqual(result["observed_exit"]["pid"], 4242)
        self.assertIn("denied", result["cleanup_errors"][0]["error"])
        self.assertFalse(MODULE.successful(result))

    def test_live_descendant_is_signaled_only_before_leader_reap(self):
        result, signals = self.run_fixture([[{"pid": 4242, "status": 5}, {"pid": 4243, "status": 2}],
                                           [{"pid": 4242, "status": 5}]])
        self.assertEqual(signals, [MODULE.signal.SIGTERM, 0])
        self.assertTrue(result["owned_descendants_settled"])
        self.assertTrue(result["owned_group_signaled"])
        self.assertEqual(len(result["darwin_group_censuses"]), 2)


if __name__ == "__main__":
    unittest.main()
