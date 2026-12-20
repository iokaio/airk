# SPDX-License-Identifier: Apache-2.0
"""Fixture routing/containment regressions, not installed native qualification."""
import copy
import contextlib
import importlib.util
import io
import json
from pathlib import Path
import sqlite3
from types import SimpleNamespace
import tempfile
import unittest

from scripts.tests.fixture_environment import private_census_base
from unittest.mock import Mock
from unittest.mock import patch


def load(name):
    spec = importlib.util.spec_from_file_location(name.replace('-', '_'), Path(__file__).parents[1] / (name + '.py'))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


storage, usage = load('check-storage-lifecycle'), load('check-usage-inputs')


class NativeScriptAuthorityTests(unittest.TestCase):
    def test_removal_requires_physical_exit_and_committed_retained_cleanup(self):
        with tempfile.TemporaryDirectory() as temporary:
            owner = Path(temporary).resolve()
            control = owner/'control'; control.mkdir()
            collection = owner/'collection'
            fixture = SimpleNamespace(owner=owner, control=control, single_image=False, catalog_authority=True)
            inactive = {'projects': [{'project': {'registration': {'binding': 'original'}}}], 'after': None}
            worker = {'identity': None}
            with contextlib.closing(sqlite3.connect(control/'service-1.4.sqlite3')) as connection:
                connection.executescript('CREATE TABLE projects(binding TEXT, registered INTEGER, cleanup_guard TEXT); '
                                         'CREATE TABLE service_removed_projects(binding TEXT); '
                                         "INSERT INTO projects VALUES('original',0,'pending');")
                self.assertFalse(storage.removal_complete(fixture, 'original', collection, inactive, worker))
                connection.execute('UPDATE projects SET cleanup_guard=NULL'); connection.commit()
                self.assertFalse(storage.removal_complete(fixture, 'original', collection, inactive, worker))
                connection.execute("INSERT INTO service_removed_projects VALUES('original')"); connection.commit()
                self.assertTrue(storage.removal_complete(fixture, 'original', collection, inactive, worker))
                collection.mkdir()
                self.assertFalse(storage.removal_complete(fixture, 'original', collection, inactive, worker))
                collection.rmdir()
                self.assertFalse(storage.removal_complete(fixture, 'original', collection, inactive, {'identity': {'pid': 1}}))
                fixture.catalog_authority = False
                self.assertFalse(storage.removal_complete(fixture, 'original', collection, inactive, worker))
                self.assertTrue(storage.removal_complete(fixture, 'original', collection, {'projects': [], 'after': None}, worker))
            for unexpected in [
                {'projects': [{'project': {'registration': {'binding': 'foreign'}}}], 'after': None},
                {**inactive, 'after': 'cursor'},
            ]:
                with self.assertRaisesRegex(AssertionError, 'Unexpected inactive'):
                    storage.removal_complete(fixture, 'original', collection, unexpected, worker)

    def test_usage_fixture_honors_private_base_and_retains_uncertain_stop_evidence(self):
        with tempfile.TemporaryDirectory() as temporary:
            base = Path(temporary).resolve(); original = base/'preserve'; original.write_bytes(b'original')
            with private_census_base(base), \
                 contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                with usage.retained_usage_fixture() as completed:
                    self.assertEqual(Path(completed).parent,base)
                self.assertFalse(Path(completed).exists())
                with self.assertRaisesRegex(RuntimeError,'uncertain Stop') as failure:
                    with usage.retained_usage_fixture() as retained:
                        Path(retained,'native-stop-evidence.json').write_text('{"outcome":"unknown"}')
                        raise RuntimeError('uncertain Stop')
            self.assertTrue(Path(retained,'native-stop-evidence.json').is_file())
            self.assertTrue(any(retained in note for note in failure.exception.__notes__))
            self.assertEqual(original.read_bytes(),b'original')

    def test_usage_accounting_and_mutations_use_exact_owner_without_changing_evidence_grant(self):
        registration = {'binding': 'exact-binding', 'root': 'original-source', 'data_root': 'exact-data', 'collection': 'fixture'}
        fixture = usage.clients.Fixture.__new__(usage.clients.Fixture)
        fixture.control, fixture.projects = Path('owned-control'), {'p': registration}
        fixture.arguments = Mock(return_value=['--catalog-session', 'exact-read-grant'])
        expected = ['--service-runtime-dir', 'owned-control', '--service-project', 'exact-binding', '--root', 'original-source',
                    '--data-dir', 'exact-data', '--collection', 'fixture']
        for command in [('usage', 'report'), ('usage', 'report', '--price-scenario', 'prices.json'), ('usage', 'policy'),
                        ('index',), ('usage', 'import', 'measurement.json'), ('usage', 'calibrate', '--record'),
                        ('usage', 'configure', '--mode', 'disabled'), ('usage', 'clear')]:
            self.assertEqual(usage.usage_arguments(fixture, 'p', command), expected)
        fixture.arguments.assert_not_called()
        self.assertEqual(storage.owner_arguments(fixture, 'p'), expected)
        with self.assertRaisesRegex(AssertionError, 'Unsupported'):
            usage.usage_arguments(fixture, 'p', ('runtime', 'uninstall'))
        self.assertEqual(registration['binding'], 'exact-binding')

    def test_project_settings_use_current_owner_or_retained_legacy_scope(self):
        fixture = storage.clients.Fixture.__new__(storage.clients.Fixture)
        fixture.management_arguments = Mock(return_value=["exact-owner"])
        fixture.arguments = Mock(return_value=["--catalog-session", "original-grant"])
        fixture.run = Mock(return_value=SimpleNamespace(stdout='{"native":true}'))
        for topology in ("split_pair", "single_image"):
            fixture.compatibility = {"topology": topology}
            for view in ("quota_policy", "quota_status", "extraction_policy", "roots", "scan_limits"):
                with self.subTest(topology=topology, view=view):
                    self.assertEqual(fixture.project_setting("registered", view), {"native": True})
                    if topology == "split_pair":
                        expected = ("exact-owner", "settings", "project", view)
                    elif view in ("quota_policy", "quota_status"):
                        expected = ("exact-owner", "settings", view)
                    else:
                        expected = ("--catalog-session", "original-grant", "settings", view)
                    self.assertEqual(fixture.run.call_args.args, expected)
        self.assertEqual(fixture.arguments.call_count, 3)
        self.assertEqual(fixture.management_arguments.call_count, 7)
        for view in ("vector_selection", "vector_status", "unknown_future_view"):
            with self.subTest(view=view), self.assertRaisesRegex(AssertionError, "Unsupported"):
                fixture.project_setting("registered", view)
        self.assertEqual(fixture.run.call_count, 10)

    def test_replacement_requires_new_owned_storage_and_native_index_grant(self):
        with tempfile.TemporaryDirectory() as temporary:
            owner = Path(temporary).resolve()
            source, fresh = owner / 'source', owner / 'fresh'
            source.mkdir(); fresh.mkdir()
            original = source / 'source.txt'; original.write_bytes(b'Preserve original source')
            previous = {'binding': 'removed-binding', 'root': str(source), 'data_root': str(owner/'removed'), 'collection': 'fixture'}
            selected = {'namespace': 'exact-namespace', 'index_id': 'old-index', 'grant_id': 'old-grant', 'project_ids': ['old-project']}
            fixture = SimpleNamespace(owner=owner, single_image=False, catalog_authority=True, named_index_scope=False,
                                      projects={'p': copy.deepcopy(previous)}, scopes={'p': copy.deepcopy(selected)})
            def native_setup(name, root, parent):
                target = parent / 'fixture'; target.mkdir()
                fixture.projects[name] = {**previous, 'binding': 'native-new-binding', 'data_root': str(target)}
                fixture.scopes[name] = {**selected, 'index_id': 'native-new-index', 'grant_id': 'native-new-grant', 'project_ids': ['native-new-project']}
            fixture.register = Mock(side_effect=native_setup)
            old, grant = storage.replacement_registration(fixture, 'p', source, fresh)
            fixture.register.assert_called_once_with('p', source, fresh)
            self.assertEqual(old, previous); self.assertEqual(grant, selected)
            self.assertEqual(original.read_bytes(), b'Preserve original source')
            self.assertEqual(selected['grant_id'], 'old-grant')

    def test_replacement_refuses_foreign_or_nonempty_storage_before_native_setup(self):
        with tempfile.TemporaryDirectory() as temporary, tempfile.TemporaryDirectory() as foreign:
            owner = Path(temporary).resolve(); occupied = owner/'occupied'; occupied.mkdir()
            marker = occupied/'preserve'; marker.write_bytes(b'unknown')
            fixture = SimpleNamespace(owner=owner, single_image=False, catalog_authority=True, projects={'p': {'binding': 'old'}}, scopes={'p': {}}, register=Mock())
            for candidate in [Path(foreign).resolve(), occupied]:
                with self.assertRaises(AssertionError):
                    storage.replacement_registration(fixture, 'p', owner, candidate)
            fixture.register.assert_not_called(); self.assertEqual(marker.read_bytes(), b'unknown')

    def test_removed_grant_requires_exact_permanent_unsubmitted_scope_refusal(self):
        selected = {'expected_catalog_revision': 4, 'grant_id': 'original-grant', 'index_id': 'original-index'}
        body = {'error': {'code': 'scoped_connection_unavailable', 'query_submitted': False, 'retryable': False},
                'requested_scope': {'confirmed': False, 'selection': {**selected, 'expected_catalog_revision': 5}}}
        def response(value):
            return SimpleNamespace(returncode=1, stdout=json.dumps({'isError': True,
                'content': [{'type': 'text', 'text': json.dumps(value)}], 'structuredContent': value}))
        storage.assert_removed_selection(response(body), selected)
        for mutate in [lambda v: v['error'].update(retryable=True), lambda v: v['error'].update(query_submitted=True),
                       lambda v: v['requested_scope']['selection'].update(grant_id='foreign'),
                       lambda v: v['requested_scope']['selection'].update(expected_catalog_revision=3)]:
            changed = copy.deepcopy(body); mutate(changed)
            with self.assertRaises(AssertionError):
                storage.assert_removed_selection(response(changed), selected)

    def test_retired_named_index_requires_tombstone_and_native_unknown_scope(self):
        index = "idx_" + "1" * 32
        retirement = {"index_id": index, "evidence": {"index": {"tombstone": True}}}
        error = {"code": "scope_name_unknown", "retryable": False,
                 "native": {"status": "failure", "code": "scope_name_unknown"}}
        result = SimpleNamespace(returncode=1, stdout="", stderr=json.dumps(error))
        storage.assert_removed_named_index(result, index, retirement)
        for code in ("registry_busy", "invalid_input", "tool_failed"):
            with self.subTest(code=code), self.assertRaises(AssertionError):
                storage.assert_removed_named_index(
                    SimpleNamespace(returncode=1, stdout="", stderr=json.dumps({**error, "code": code})),
                    index, retirement)
        with self.assertRaises(AssertionError):
            storage.assert_removed_named_index(result, "idx_" + "2" * 32, retirement)

    def test_actual_cli_tombstone_preflight_refusal_requires_exact_native_retirement(self):
        selected = {'namespace':'native-namespace','index_id':'original-index'}
        retirement = {'status':'catalog_index_retirement_evidence','index_id':'original-index',
                      'evidence':{'index':{'tombstone':True},'catalog_clock':{'namespace':'native-namespace'}}}
        response = SimpleNamespace(returncode=1,stdout='',stderr='Error: selected catalog index metadata is not ready\n')
        storage.assert_removed_selection(response,selected,retirement)
        with self.assertRaises(AssertionError): storage.assert_removed_selection(response,selected)
        for error in ['Error: broker_busy','Error: service_unavailable','Error: selected catalog index is unknown']:
            with self.assertRaises(AssertionError):
                storage.assert_removed_selection(SimpleNamespace(returncode=1,stdout='',stderr=error),selected,retirement)


if __name__ == '__main__':
    unittest.main()
