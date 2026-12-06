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


if __name__ == "__main__":
    unittest.main()
