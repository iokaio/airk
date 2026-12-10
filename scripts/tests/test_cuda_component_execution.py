# SPDX-License-Identifier: Apache-2.0
"""Literal refusal controls; no process launch, fixtures, cache or GPU work."""
import ctypes
import importlib.util
import os
import subprocess
from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import patch, mock_open
import json

SOURCE = Path(__file__).resolve().parents[1] / 'cuda-component-execution.py'
spec = importlib.util.spec_from_file_location('cuda_component_execution', SOURCE)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)


def pin(name, sha='a'):
    return {'path': 'C:/literal/' + name, 'bytes': 10, 'sha256': sha * 64}


class HostCustody(unittest.TestCase):
    def test_finite_rejects_bool_nan_infinity(self):
        for value in [True, False, float('nan'), float('inf'), -1, None]:
            self.assertFalse(m.finite(value))

    def test_token_owner_actual_read_only(self):
        if os.name != 'nt':
            self.skipTest('Windows token observation')
        powershell = Path(os.environ['SystemRoot']) / 'System32/WindowsPowerShell/v1.0/powershell.exe'
        observed = subprocess.check_output(
            [str(powershell), '-NoProfile', '-NonInteractive', '-Command',
             '[Security.Principal.WindowsIdentity]::GetCurrent().Owner.Value'],
            text=True, timeout=15,
        ).strip()
        if observed != m.SID:
            self.skipTest('real token custody case needs the recorded campaign account and default owner')
        self.assertEqual(m.token_owner(ctypes.c_void_p(-1)), observed)


class JobReadback(unittest.TestCase):
    class API:
        def __init__(self, process=17179869184, job=17179869184, flags=8968, alter=False):
            self.process, self.job, self.flags = process, job, flags
            self.alter = alter
            self.writes = 0

        def QueryInformationJobObject(self, job, kind, pointer, size, returned):
            value = pointer._obj
            value.process, value.job = self.process, self.job
            value.basic.flags, value.basic.active = self.flags, 2
            return 1

        def SetInformationJobObject(self, job, kind, pointer, size):
            value = pointer._obj
            self.writes += 1
            self.process, self.job = value.process, value.job + int(self.alter)
            self.flags = value.basic.flags
            return 1

    def test_original_process_and_frozen_job_readback(self):
        api = self.API()
        result = m.configure_job(api, 42)
        self.assertEqual(result, {'process_bytes': 17179869184, 'job_bytes': 25769803776,
                                  'flags': 8968, 'active_limit': 2})
        self.assertEqual(api.writes, 1)

    def test_wrong_original_process_refuses_before_write(self):
        api = self.API(process=8589934592)
        with self.assertRaises(ValueError):
            m.configure_job(api, 42)
        self.assertEqual(api.writes, 0)

    def test_wrong_original_flags_refuse_before_write(self):
        api = self.API(flags=768)
        with self.assertRaises(ValueError):
            m.configure_job(api, 42)
        self.assertEqual(api.writes, 0)

    def test_changed_readback_refuses(self):
        api = self.API(alter=True)
        with self.assertRaises(ValueError):
            m.configure_job(api, 42)
        self.assertEqual(api.writes, 1)

class BatchedGuard(unittest.TestCase):
    def setUp(self):
        self.plan = {'checked_guard': pin('guard.ps1'), 'powershell': pin('pwsh.exe')}
        self.paths = [m.ROOT / 'first.json', m.ROOT / 'second.json']
        self.base = SimpleNamespace(pinned=lambda value: value)
        self.mutate = lambda value: None
        self.reply = None

    def process(self, argv, **kwargs):
        payload = json.loads(kwargs['input'])
        value = {'schema': 'airk.human-output-audit/1', 'elapsed_seconds': .2, 'expired': False,
                 'results': [{'index': i, 'passed': True, 'error': None} for i in range(len(payload['entries']))]}
        self.mutate(value)
        self.reply = value
        return SimpleNamespace(stdout=json.dumps(value))

    def invoke(self, **kwargs):
        with patch.object(m, 'base', return_value=self.base), patch.object(m.subprocess, 'run', side_effect=self.process) as run:
            result = m.guard_many(self.plan, self.paths, True, **kwargs)
        return result, run

    def test_one_process_for_exact_path_roster_and_remaining_budget(self):
        with patch.object(m.time, 'monotonic', return_value=50):
            result, run = self.invoke(deadline=53)
        self.assertEqual(run.call_count, 1)
        self.assertEqual(run.call_args.kwargs['timeout'], 3)
        payload = json.loads(run.call_args.kwargs['input'])
        self.assertEqual(payload['budget'], 3)
        self.assertEqual(payload['entries'], [{'path': str(p), 'root': str(m.ROOT), 'created': True} for p in self.paths])
        self.assertEqual(result, {str(p): None for p in self.paths})

    def test_original_expiry_refuses_before_spawn(self):
        with patch.object(m.time, 'monotonic', return_value=53), patch.object(m, 'base', return_value=self.base), patch.object(m.subprocess, 'run') as run:
            with self.assertRaisesRegex(ValueError, 'deadline expired'):
                m.guard_many(self.plan, self.paths, deadline=53)
        run.assert_not_called()

    def test_parent_clock_expiry_after_reply_refuses(self):
        with patch.object(m.time, 'monotonic', side_effect=[50, 53]):
            with self.assertRaisesRegex(ValueError, 'deadline expired'):
                self.invoke(deadline=53)

    def test_batch_expiry_does_not_accept_earlier_passed_rows(self):
        self.mutate = lambda value: value.update(expired=True)
        result, _ = self.invoke(collect_errors=True)
        self.assertTrue(all('deadline expired' in error for error in result.values()))

    def test_expiry_retains_actual_path_refusal_as_well(self):
        def mutate(value):
            value['expired'] = True
            value['results'][0].update(passed=False, error='foreign owner')
        self.mutate = mutate
        result, _ = self.invoke(collect_errors=True)
        self.assertIn('deadline expired', result[str(self.paths[0])])
        self.assertIn('foreign owner', result[str(self.paths[0])])
        self.assertEqual(result[str(self.paths[1])], 'original output audit deadline expired')

    def test_missing_path_result_refuses(self):
        self.mutate = lambda value: value['results'].pop()
        with self.assertRaisesRegex(ValueError, 'reply differs'):
            self.invoke()

    def test_reordered_path_result_refuses(self):
        self.mutate = lambda value: value['results'].reverse()
        with self.assertRaisesRegex(ValueError, 'path result differs'):
            self.invoke()

    def test_boolean_index_cannot_replace_exact_integer(self):
        self.mutate = lambda value: value['results'][0].update(index=False)
        with self.assertRaisesRegex(ValueError, 'path result differs'):
            self.invoke()

    def test_path_refusal_preserved_while_later_success_retained(self):
        self.mutate = lambda value: value['results'][0].update(passed=False, error='foreign owner')
        result, _ = self.invoke(collect_errors=True)
        self.assertEqual(result, {str(self.paths[0]): 'foreign owner', str(self.paths[1]): None})
        with self.assertRaisesRegex(ValueError, 'foreign owner'):
            self.invoke()

    def test_duplicate_or_empty_roster_refuses(self):
        for paths in [[], [self.paths[0], self.paths[0]]]:
            with self.subTest(paths=paths), self.assertRaises(ValueError):
                m.guard_many(self.plan, paths)

    def test_subprocess_timeout_propagates(self):
        with patch.object(m, 'base', return_value=self.base), patch.object(m.subprocess, 'run', side_effect=m.subprocess.TimeoutExpired('pwsh', 1)):
            with self.assertRaises(m.subprocess.TimeoutExpired):
                m.guard_many(self.plan, self.paths)

    def test_retention_budget_stays_ten_without_refreshing_execution_clock(self):
        with patch.object(m.time, 'monotonic', return_value=1000):
            self.assertEqual(m.audit_timeout(None), 10)
            with self.assertRaises(ValueError):
                m.audit_timeout(999)
        with patch.object(m, 'guard') as guard, patch.object(m.Path, 'open', mock_open()), patch.object(m.os, 'fsync'):
            m.write_new(self.plan, self.paths[0], {'complete': False, 'whole_phase_expired': True})
        self.assertEqual(guard.call_count, 2)
        self.assertEqual(guard.call_args_list[0].kwargs, {})
        self.assertEqual(guard.call_args_list[1].args, (self.plan, self.paths[0], True))


if __name__ == '__main__':
    unittest.main()
