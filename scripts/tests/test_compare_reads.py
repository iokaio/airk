# SPDX-License-Identifier: Apache-2.0
"""Upgrade comparison in scripts/integrated-suite/compare-reads.py (`same` mode)."""
import importlib.util
import json
from pathlib import Path
import sys
import tempfile
import unittest

SCRIPTS = Path(__file__).parents[1]
sys.path.insert(0, str(SCRIPTS))
SPEC = importlib.util.spec_from_file_location("compare_reads", SCRIPTS / "integrated-suite" / "compare-reads.py")
COMPARE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(COMPARE)


def envelope(fingerprint, scope_digest, *, generation=54, revision=43, observed=1):
    body = {
        "generation": generation,
        "observed_unix_ms": observed,
        "request_id": f"request-{observed}",
        "publication": {"token": f"airk-r1:fictional:{generation}"},
        "scope_observation": {
            "schema": 1, "qualifier": "selected_subset", "fingerprint": fingerprint,
            "selection": {"owner": "agent", "scope_identity": "c" * 64, "catalog_revision": revision},
            "members": [{"index_id": "idx_fictional", "memberships": [], "policy_digest": None,
                         "policy_epoch": 0, "source_revision": 2, "source_root_ids": ["src_fictional"]}],
        },
        "source_verification": {"schema": "airk.saved-source-verification/1",
                                "scope_digest": scope_digest, "selection_digest": scope_digest},
        "hits": [{"path": "a.rs", "line": 3}],
    }
    return {"content": [{"type": "text", "text": json.dumps(body)}], "isError": False, "structuredContent": body}


class UpgradeComparisonTests(unittest.TestCase):
    def run_same(self, before, after):
        with tempfile.TemporaryDirectory() as directory:
            paths = [Path(directory) / name for name in ("before.json", "after.json")]
            for path, value in zip(paths, (before, after)):
                path.write_text(json.dumps(value), encoding="utf-8")
            COMPARE.check_same([str(path) for path in paths])

    def test_new_service_instance_grant_digests_match(self):
        self.run_same(envelope("a" * 64, "1" * 64, observed=1), envelope("b" * 64, "2" * 64, observed=2))

    def test_scope_members_selection_and_results_stay_exact(self):
        before = envelope("a" * 64, "1" * 64)
        for after in (envelope("b" * 64, "2" * 64, revision=44), envelope("b" * 64, "2" * 64, generation=55)):
            with self.assertRaises(ValueError):
                self.run_same(before, after)
        changed = envelope("b" * 64, "2" * 64)
        for copy in (json.loads(changed["content"][0]["text"]), changed["structuredContent"]):
            copy["scope_observation"]["members"][0]["source_revision"] = 3
        changed["content"][0]["text"] = json.dumps(changed["structuredContent"])
        with self.assertRaisesRegex(ValueError, "members/0/source_revision"):
            self.run_same(before, changed)

    def test_digest_shape_is_still_checked(self):
        with self.assertRaisesRegex(ValueError, "Invalid read-owner digest"):
            self.run_same(envelope("a" * 64, "1" * 64), envelope("not-a-digest", "2" * 64))

    def test_reads_without_scope_compare_exactly_after_timing(self):
        self.run_same({"pages": [{"items": [1], "observed_unix_ms": 1}]},
                      {"pages": [{"items": [1], "observed_unix_ms": 2}]})
        with self.assertRaises(ValueError):
            self.run_same({"pages": [{"items": [1]}]}, {"pages": [{"items": [2]}]})


def plane_read(owner, identity, fingerprint, *, read_scope=None, index="idx_fictional", hits=None):
    """One fictional search read as a transport delivers it under its owner plane."""
    selection = {"owner": owner, "scope_identity": identity, "catalog_revision": 49}
    body = {
        "scope_observation": {
            "schema": 1, "qualifier": "selected_subset", "fingerprint": fingerprint, "selection": dict(selection),
            "members": [{"index_id": index, "memberships": [{"membership_revision": 1, "project_id": "prj_fictional"}],
                         "policy_digest": None, "policy_epoch": 0, "source_revision": 2,
                         "source_root_ids": ["src_fictional"]}],
        },
        "hits": hits or [{"path": "a.rs", "line": 3}],
    }
    if read_scope is not None:
        body["read_scope"] = read_scope
    return {"content": [{"type": "text", "text": json.dumps(body)}], "isError": False, "structuredContent": body,
            "_meta": {COMPARE.SCORING_META: {"state": "scored", "scope": dict(selection)}}}


class PlaneParityTests(unittest.TestCase):
    """5.10: the same read through the open agent route and the Admin I3 route."""

    def agent(self, **changes):
        options = {"read_scope": {"index_ids": ["idx_fictional"], "source": "named"}}
        options.update(changes)
        return plane_read("agent", "7" * 64, "0" * 64, **options)

    def test_owner_plane_identities_and_open_route_read_scope_are_neutral(self):
        self.assertEqual(COMPARE.plane_neutral(self.agent()),
                         COMPARE.plane_neutral(plane_read("admin", "c" * 64, "e" * 64)))

    def test_members_and_results_stay_exact(self):
        admin = COMPARE.plane_neutral(plane_read("admin", "c" * 64, "e" * 64))
        self.assertNotEqual(COMPARE.plane_neutral(self.agent(hits=[{"path": "b.rs", "line": 3}])), admin)
        self.assertNotEqual(COMPARE.plane_neutral(plane_read("admin", "c" * 64, "e" * 64, index="idx_other")),
                            COMPARE.plane_neutral(self.agent()))

    def test_read_scope_must_name_the_read_members(self):
        with self.assertRaisesRegex(ValueError, "read_scope does not name"):
            COMPARE.plane_neutral(self.agent(read_scope={"index_ids": ["idx_other"], "source": "named"}))

    def test_unknown_plane_and_digest_shapes_are_refused(self):
        with self.assertRaisesRegex(ValueError, "unknown read owner plane"):
            COMPARE.plane_neutral(plane_read("browser", "c" * 64, "e" * 64))
        with self.assertRaisesRegex(ValueError, "Invalid read-owner digest"):
            COMPARE.plane_neutral(plane_read("admin", "c" * 64, "not-a-digest"))

    def test_scoring_disclosure_must_repeat_the_read_selection(self):
        read = plane_read("admin", "c" * 64, "e" * 64)
        read["_meta"][COMPARE.SCORING_META]["scope"]["scope_identity"] = "d" * 64
        with self.assertRaisesRegex(ValueError, "different selection"):
            COMPARE.plane_neutral(read)


if __name__ == "__main__":
    unittest.main()
