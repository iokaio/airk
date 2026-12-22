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
from unittest.mock import Mock, call, patch


def load(name):
    spec = importlib.util.spec_from_file_location(name.replace('-', '_'), Path(__file__).parents[1] / (name + '.py'))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


storage = load('check-storage-lifecycle')


class NativeScriptAuthorityTests(unittest.TestCase):
    def test_storage_source_change_waits_for_follow_up_under_the_same_review(self):
        fixture = SimpleNamespace(named_index_scope=True)
        removal = {"operation": "remove_root", "alias": "requirements"}
        review = Mock()
        review.registration = {"binding": "project"}
        completion = {"job": {"id": "remove"}}
        review.source_change.return_value = completion

        def event(kind, state, job):
            return {"project": "project", "job_kind": kind, "kind": state, "job": job}

        def page(events, tail):
            return {"status": "events", "page": {"events": events, "retained_prefix_lost": False,
                                                "next": None, "tail": tail}}

        review.rpc.side_effect = [
            page([event("verify", "job_succeeded", "earlier"),
                  event("configure", "job_succeeded", "remove")], "after-remove"),
            page([event("index", "job_running", "refresh")], "during-index"),
            page([event("index", "job_succeeded", "refresh"),
                  event("verify", "job_pending", "audit")], "during-verify"),
            page([event("verify", "job_succeeded", "audit")], "after-verify"),
        ]
        with patch.object(storage.reviewed_source, "SourceReview", return_value=review) as create:
            self.assertIs(storage.change_source(fixture, "storage-fixture", removal), completion)
        create.assert_called_once_with(fixture, "storage-fixture")
        reads = [call.rpc({"events": {"project": "project", "cursor": cursor, "limit": 32}})
                 for cursor in (None, "after-remove", "during-index", "during-verify")]
        self.assertEqual(review.method_calls, [call.source_change(removal),
                                              reads[0], call.pause(), reads[1], call.pause(),
                                              reads[2], call.pause(), reads[3], call.idle()])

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

    def test_source_job_progress_binds_the_owner_and_exact_job(self):
        fixture = storage.clients.Fixture.__new__(storage.clients.Fixture)
        fixture.projects = {"registered": {"binding": "owned"}}
        work = {"job": "accepted", "extracted_files": 1, "committed_changes": 2}
        observation = {"job": {"id": "accepted"}, "progress": work}
        fixture.rpc = Mock(return_value={"status": "progress", "project": "owned", "observation": observation})
        self.assertEqual(fixture.source_job_progress("registered", {"id": "accepted"}), work)
        fixture.rpc.assert_called_once_with({"progress": {"project": "owned"}})
        self.assertIsNone(fixture.source_job_progress("registered", {"id": "earlier"}))
        fixture.rpc.return_value["project"] = "foreign"
        with self.assertRaises(AssertionError):
            fixture.source_job_progress("registered", {"id": "accepted"})

    def test_project_settings_collect_the_same_snapshot_before_unwrapping(self):
        fixture = storage.clients.Fixture.__new__(storage.clients.Fixture)
        fixture.compatibility = {"topology": "split_pair"}
        fixture.projects = {"registered": {"binding": "owned"}}
        frames = [
            {"status": "native_read", "result": {
                "digest": "snapshot", "total_items": 3, "cursor": "next-record",
                "items": [
                    {"path": [{"key": "project"}], "value": "owned"},
                    {"path": [{"key": "value"}, {"key": "configured_detail"}], "value": "agent_lean"},
                ],
            }},
            {"status": "native_read", "result": {
                "digest": "snapshot", "total_items": 3, "cursor": None,
                "items": [{"path": [{"key": "value"}, {"key": "rules"}, {"index": 0}], "value": {"name": "fixture"}}],
            }},
        ]
        fixture.owner_control = Mock(side_effect=frames)
        self.assertEqual(fixture.project_setting("registered", "extraction_policy"),
                         {"configured_detail": "agent_lean", "rules": [{"name": "fixture"}]})
        self.assertEqual(fixture.owner_control.call_args_list[1].args[0]["native_read"]["request"]
                         ["settings"]["cursor"], "next-record")
        frames[1]["result"]["digest"] = "changed"
        fixture.owner_control.side_effect = frames
        with self.assertRaises(AssertionError):
            fixture.project_setting("registered", "extraction_policy")

    def test_project_settings_use_current_owner_or_retained_legacy_scope(self):
        fixture = storage.clients.Fixture.__new__(storage.clients.Fixture)
        fixture.management_arguments = Mock(return_value=["exact-owner"])
        fixture.arguments = Mock(return_value=["--catalog-session", "original-grant"])
        fixture.run = Mock(return_value=SimpleNamespace(stdout='{"native":true}'))
        fixture.projects = {"registered": {"binding": "exact-binding"}}
        fixture.owner_control = Mock(return_value={"status": "native_read", "result": {
            "cursor": None, "digest": "fixture-snapshot", "total_items": 1,
            "items": [{"path": [], "value": {"project": "exact-binding", "value": {"native": True}}}]}})
        for topology in ("split_pair", "single_image"):
            fixture.compatibility = {"topology": topology}
            for view in ("quota_policy", "quota_status", "extraction_policy", "roots", "scan_limits"):
                with self.subTest(topology=topology, view=view):
                    result = fixture.project_setting("registered", view)
                    if topology == "split_pair":
                        self.assertEqual(result, {"native": True})
                        fixture.owner_control.assert_called_with({"native_read": {
                            "project": "exact-binding", "request": {"settings": {"view": view, "cursor": None, "max_bytes": 20 << 10}}}})
                        fixture.run.assert_not_called()
                        continue
                    self.assertEqual(result, {"native": True})
                    if view in ("quota_policy", "quota_status"):
                        expected = ("exact-owner", "settings", view)
                    else:
                        expected = ("--catalog-session", "original-grant", "settings", view)
                    self.assertEqual(fixture.run.call_args.args, expected)
        self.assertEqual(fixture.arguments.call_count, 3)
        self.assertEqual(fixture.management_arguments.call_count, 2)
        for view in ("vector_selection", "vector_status", "unknown_future_view"):
            with self.subTest(view=view), self.assertRaisesRegex(AssertionError, "Unsupported"):
                fixture.project_setting("registered", view)
        self.assertEqual(fixture.run.call_count, 5)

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

    def test_a_removed_folder_needs_its_tombstone_and_a_public_unknown_scope(self):
        index = "idx_" + "1" * 32
        retirement = {"index_id": index, "evidence": {"index": {"tombstone": True}}}
        def reply(code="scope_name_unknown", retryable=False, command="search", exit=1, **extra):
            return SimpleNamespace(returncode=exit, stderr="", stdout=json.dumps({
                "schema": "airk.cli/1", "ok": False, "command": command,
                "error": {"code": code, "retryable": retryable, "message": "Unknown."}, **extra}))
        storage.assert_removed_index(reply(), index, retirement)
        for changed in (reply("registry_busy"), reply("invalid_input"), reply(retryable=True), reply(data={"results": []}),
                        reply(command="read"), reply(exit=2)):
            with self.subTest(document=changed.stdout), self.assertRaises(AssertionError):
                storage.assert_removed_index(changed, index, retirement)
        with self.assertRaises(AssertionError):
            storage.assert_removed_index(reply(), "idx_" + "2" * 32, retirement)
        with self.assertRaises(AssertionError):
            storage.assert_removed_index(reply(), index, {**retirement, "evidence": {"index": {"tombstone": False}}})


if __name__ == '__main__':
    unittest.main()
