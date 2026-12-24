# SPDX-License-Identifier: Apache-2.0
"""Cold-client harness tests exercise scheduling, refusal and sibling cleanup."""
import copy
import importlib.util
import json
from pathlib import Path
import threading
import unittest
from types import SimpleNamespace
from unittest.mock import Mock, patch

SPEC = importlib.util.spec_from_file_location('cold_clients', Path(__file__).parents[1] / 'check-service-clients.py')
CLIENTS = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CLIENTS)

TOOLS = ('project_overview', 'search', 'read_source', 'map_change', 'related_code', 'airk_help')
STATUS = {'schema': 'airk.index.status/3', 'index_state': 'available', 'files': 0, 'publication': {'token': 'empty'}}


class Network:
    def __init__(self, fixture):
        self.fixture = fixture
        self.connection = SimpleNamespace(timeout=None, sock=None)
        self.closed = False
        self.replies = {}

    def send(self, request):
        method = request['method']
        self.fixture.calls.append(method)
        if method == 'initialize':
            assert request['id'] == 1
            self.replies[1] = {'result': {'serverInfo': {'name': 'airk'}}}
        elif method == 'tools/list':
            assert request['id'] == 2
            self.replies[2] = {'result': {'tools': [{'name': tool} for tool in TOOLS]}}
        else:
            assert method == 'notifications/initialized', request

    def api_read(self, name, arguments):
        self.fixture.calls.append('api_read')
        assert name == 'index_status' and arguments == {}, (name, arguments)
        transport = CLIENTS.http_transport()
        body = self.fixture.loopback_body or transport.UNKNOWN_AGENT_TOOL
        envelope = {'isError': True, 'content': [{'type': 'text', 'text': json.dumps(body)}],
                    'structuredContent': body}
        raise transport.HttpRefused(self.fixture.loopback_status, envelope)

    def receive(self, identifier):
        return self.replies.pop(identifier)

    def close(self):
        self.closed = True


class Fixture:
    single_image = catalog_authority = True
    scopes = {'cold': {'index_id': 'index'}}

    def __init__(self, *, fail_open=False, split=True):
        self.cli = 'airk' if split else None
        self.sessions = []
        self.calls = []
        self.status = copy.deepcopy(STATUS)
        self.folder_ids = ['index']
        self.fail_open = fail_open
        self.barrier = None
        self.loopback_status = 404
        self.loopback_body = None
        self.deadlines = []
        self.assert_alive = Mock()

    def open_service(self):
        return ('--service-runtime-dir', 'private-fixture')

    def run(self, *args, check, timeout):
        assert args == (*self.open_service(), 'index', 'status', '--in', 'index', '--json') and not check, args
        self.calls.append('index status')
        self.deadlines.append(CLIENTS.time.monotonic() + timeout)
        if self.barrier:
            self.barrier.wait(timeout=5)
        document = {'schema': 'airk.cli/1', 'ok': True, 'command': 'index status', 'data': {
            'folders': [{'index_id': index, 'index_status': copy.deepcopy(self.status)} for index in self.folder_ids]}}
        return SimpleNamespace(stdout=json.dumps(document), stderr='', returncode=0)

    def open_http(self, name, client):
        assert name == 'cold'
        if self.fail_open and client.endswith('-1'):
            raise ValueError('injected admission failure')
        network = Network(self)
        self.sessions.append(network)
        return network


class ColdClientsTests(unittest.TestCase):
    def test_both_admission_modes_have_four_parallel_first_reads_and_no_warmup(self):
        for split in (True, False):
            for mode in ('sequential', 'concurrent'):
                with self.subTest(mode=mode, split=split):
                    fixture = Fixture(split=split)
                    fixture.barrier = threading.Barrier(4)
                    result = CLIENTS.cold_first_status(fixture, mode)
                    self.assertEqual(result['clients'], 4)
                    self.assertEqual(len(result['observations']), 4)
                    self.assertFalse(result['diagnostic_warmup'])
                    self.assertEqual(fixture.calls[:8].count('initialize'), 4)
                    self.assertEqual(fixture.calls[:8].count('notifications/initialized'), 4)
                    self.assertEqual(fixture.calls.count('tools/list'), 4)
                    self.assertEqual(fixture.calls.count('index status'), 4)
                    self.assertEqual(fixture.calls.count('api_read'), 1 if split else 0)
                    expected = {'initialize', 'notifications/initialized', 'tools/list', 'index status'}
                    if split:
                        expected.add('api_read')
                        self.assertGreater(fixture.calls.index('api_read'),
                                           max(i for i, call in enumerate(fixture.calls) if call == 'index status'))
                    self.assertEqual(set(fixture.calls), expected)
                    self.assertEqual(len(fixture.sessions), 4)
                    self.assertTrue(all(session.closed for session in fixture.sessions))
                    fixture.assert_alive.assert_called_once()

    def test_status_keeps_original_sixty_second_budget_starting_after_admission(self):
        fixture = Fixture()
        clock = {'now': 1000}
        original = fixture.open_http

        def opened(name, client):
            clock['now'] += 1
            return original(name, client)

        fixture.open_http = opened
        with patch.object(CLIENTS.time, 'monotonic', side_effect=lambda: clock['now']):
            CLIENTS.cold_first_status(fixture, 'sequential')
        self.assertEqual(fixture.deadlines, [1064] * 4)
        fixture = Fixture()
        with patch.object(CLIENTS.time, 'monotonic', return_value=1000):
            CLIENTS.cold_first_status(fixture, 'sequential', case_deadline=1010)
        self.assertEqual(fixture.deadlines, [1010] * 4)

    def test_failed_concurrent_open_collects_and_closes_every_successful_sibling(self):
        fixture = Fixture(fail_open=True)
        with self.assertRaisesRegex(ValueError, 'admission failure'):
            CLIENTS.cold_first_status(fixture, 'concurrent')
        self.assertEqual(len(fixture.sessions), 3)
        self.assertTrue(all(session.closed for session in fixture.sessions))
        self.assertFalse({'api_read', 'tools/list', 'index status'} & set(fixture.calls))

    def test_first_status_refuses_widened_scope_indexed_or_unknown_result(self):
        changes = [
            (lambda f: f.folder_ids.clear(), ValueError),
            (lambda f: f.folder_ids.__setitem__(0, 'other'), AssertionError),
            (lambda f: f.folder_ids.append('other'), ValueError),
            (lambda f: f.status.update(schema='airk.index.status/2'), AssertionError),
            (lambda f: f.status.update(files=1), AssertionError),
            (lambda f: f.status.update(publication=None), AssertionError),
            (lambda f: f.status.update(index_state='unknown'), AssertionError),
        ]
        for mutate, expected_error in changes:
            fixture = Fixture()
            mutate(fixture)
            with self.subTest(folders=fixture.folder_ids, status=fixture.status), self.assertRaises(expected_error):
                CLIENTS.cold_first_status(fixture, 'sequential')
            self.assertTrue(all(session.closed for session in fixture.sessions))

    def test_loopback_refusal_and_unavailable_empty_status(self):
        fixture = Fixture()
        fixture.status.update(index_state='unavailable', files=None, publication=None)
        self.assertEqual(len(CLIENTS.cold_first_status(fixture, 'concurrent')['observations']), 4)
        for status, body in ((400, None), (404, CLIENTS.http_transport().AGENT_UNAVAILABLE)):
            fixture = Fixture()
            fixture.loopback_status, fixture.loopback_body = status, body
            with self.subTest(status=status, body=body), self.assertRaises(AssertionError):
                CLIENTS.cold_first_status(fixture, 'sequential')
            self.assertTrue(all(session.closed for session in fixture.sessions))


if __name__ == '__main__':
    unittest.main()
