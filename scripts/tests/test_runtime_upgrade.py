# SPDX-License-Identifier: Apache-2.0
"""Shared fixture setup; no native runtime is launched."""
import importlib.util
import os
from pathlib import Path
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location("runtime_upgrade", Path(__file__).parents[1] / "check-runtime-upgrade.py")
UPGRADE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(UPGRADE)


class SharedFixtureSetupTests(unittest.TestCase):
    def test_owned_git_rules_preserve_local_corpus_and_refuse_changed_config(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            local = root / ".gitignore"
            local.write_text("private-fixture.txt\n")
            original = dict(os.environ)
            environment = UPGRADE.isolated_git_environment(root)
            self.assertEqual(dict(os.environ),original)
            self.assertTrue(Path(environment["GIT_CONFIG_GLOBAL"]).is_relative_to(root))
            self.assertEqual(environment["GIT_CONFIG_NOSYSTEM"],"1")
            self.assertEqual(local.read_text(),"private-fixture.txt\n")
            self.assertEqual(UPGRADE.isolated_git_environment(root),environment)
            config = Path(environment["GIT_CONFIG_GLOBAL"])
            config.write_text("unexpected preexisting rules")
            with self.assertRaisesRegex(RuntimeError,"changed"):
                UPGRADE.isolated_git_environment(root)
            self.assertEqual(config.read_text(),"unexpected preexisting rules")

    def test_reviewed_fixture_uses_only_explicit_native_setup_and_one_source_grant(self):
        with tempfile.TemporaryDirectory() as parent:
            source, data = Path(parent) / "source", Path(parent) / "data"
            source.mkdir(); data.mkdir()
            calls = []
            registration = {"binding": "fixture", "root": str(source), "data_root": str(data), "collection": "upgrade"}
            revision = 1
            def rpc(method):
                nonlocal revision
                calls.append(method)
                if method == "request_epoch": return {"namespace": "native", "epoch": 7}
                name, body = next(iter(method.items()))
                if name == "catalog_host_context": return {"descriptor": {"namespace": "native", "catalog_revision": revision}}
                if name == "catalog_index_setup_draft": return {"draft": {"native": "unchanged"}}
                if name == "catalog_index_setup_apply":
                    self.assertEqual(body["draft"], {"native": "unchanged"}); revision += 1
                    return {"status": "catalog_index_setup_applied", "receipt": {"stage": "ready", "catalog_revision": revision, "index_id": "idx_fixture", "source_ids": ["src_fixture"]}}
                if name == "catalog_preview": return {"preview_digest": "native-preview"}
                if name == "catalog_apply":
                    self.assertEqual(body["preview_digest"], "native-preview"); revision += 1
                    return {"status": "catalog_applied", "receipt": {"catalog_revision": revision}}
                if name == "catalog_grant_draft": return {"draft": {"request": {"operation": {"grant": {"id": "grt_fixture"}}}, "preview_digest": "native-preview"}}
                if name == "catalog_detail": return {"detail": {"item": {"value": {"backing": registration}}}}
                self.fail(f"Unexpected fixture mutation: {method}")
            actual, selected = UPGRADE.reviewed_fixture(rpc, source, data)
            self.assertEqual(actual, registration)
            setup = next(row["catalog_index_setup_draft"]["selection"] for row in calls if isinstance(row, dict) and "catalog_index_setup_draft" in row)
            self.assertEqual((setup["primary_root"], setup["data_root"], setup["additional_roots"], setup["setup_watch"]), (str(source), str(data), [], False))
            member = next(row["catalog_preview"]["request"]["operation"]["membership"] for row in calls if isinstance(row, dict) and "catalog_preview" in row and row["catalog_preview"]["request"]["operation"]["operation"] == "set_membership")
            self.assertEqual(member["scope"], [{"source_root_id": "src_fixture", "kind": "subtree", "path": ""}])
            grant = next(row["catalog_grant_draft"]["selection"] for row in calls if isinstance(row, dict) and "catalog_grant_draft" in row)
            self.assertEqual(grant["index_ids"], ["idx_fixture"])
            self.assertEqual(grant["project_ids"], selected["project_ids"])
            self.assertEqual(len(selected["project_ids"]), 1)

    def test_a_current_pair_gets_one_group_with_the_whole_folder_and_no_grant(self):
        with tempfile.TemporaryDirectory() as parent:
            source, data = Path(parent) / "source", Path(parent) / "data"
            source.mkdir(); data.mkdir()
            registration = {"binding": "fixture", "root": str(source), "data_root": str(data), "collection": "pair"}
            operations = []
            def rpc(method):
                if method == "request_epoch": return {"namespace": "native", "epoch": 7}
                name, body = next(iter(method.items()))
                if name == "catalog_host_context":
                    return {"descriptor": {"namespace": "native", "catalog_revision": 2 + len(operations)}}
                if name == "catalog_index_setup_draft": return {"draft": {"native": "unchanged"}}
                if name == "catalog_index_setup_apply":
                    return {"status": "catalog_index_setup_applied", "receipt": {"stage": "ready", "catalog_revision": 2,
                            "index_id": "idx_fixture", "source_ids": ["src_fixture"]}}
                if name == "catalog_preview": return {"preview_digest": "native-preview"}
                if name == "catalog_apply":
                    operations.append(body["request"]["operation"])
                    return {"status": "catalog_applied", "receipt": {"catalog_revision": 2 + len(operations)}}
                if name == "catalog_detail": return {"detail": {"item": {"value": {"backing": registration}}}}
                self.fail(f"A current pair has no such request: {method}")
            actual, selected = UPGRADE.reviewed_fixture(rpc, source, data, collection="pair", persistent_grant=False)
            self.assertEqual(actual, registration)
            [operation] = operations
            self.assertEqual(operation["operation"], "create_group")
            self.assertEqual(operation["rules"], [{"at": {"index_id": "idx_fixture", "source_root_id": "src_fixture", "path": ""},
                                                   "mode": "subtree"}])
            self.assertEqual(selected["project_ids"], [operation["id"]])
            self.assertEqual((selected["index_id"], selected["expected_catalog_revision"]), ("idx_fixture", 3))
            self.assertNotIn("grant_id", selected)


if __name__ == "__main__":
    unittest.main()
