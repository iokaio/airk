# SPDX-License-Identifier: Apache-2.0
"""Independent tiny golds for retrieval metrics and frozen-source refusal."""
import importlib.util
from pathlib import Path
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location("retrieval_baseline", Path(__file__).with_name("baseline.py"))
baseline = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(baseline)


class BaselineTests(unittest.TestCase):
    def test_complementary_role_is_not_satisfied_by_redundant_definition_hits(self):
        result = baseline.assess([0, 1, 2], [{0, 1}, {2}], 2)
        self.assertEqual(result["role_recall"], 0.5)
        self.assertFalse(result["all_roles"])
        self.assertEqual(result["roles_hit"], [True, False])

    def test_late_critical_evidence_does_not_count_beyond_selected_budget(self):
        self.assertEqual(baseline.assess([0, 1, 2], [{2}], 2)["role_recall"], 0)
        self.assertEqual(baseline.assess([0, 1, 2], [{2}], 3)["role_recall"], 1)

    def test_missing_gold_anchor_refuses_instead_of_zero_denominator_success(self):
        task = {"id": "independent", "split": "development",
                "required_evidence": [{"role": "exception", "path": "a.md", "anchor": "missing"}]}
        with self.assertRaisesRegex(ValueError, "missing independent gold"):
            baseline.gold_sets([task], [{"path": "a.md", "text": "ordinary rule"}])
        with self.assertRaisesRegex(ValueError, "empty task"):
            baseline.gold_sets([], [])

    def test_dirty_source_bytes_do_not_satisfy_frozen_revision(self):
        source = {"revision": "a" * 40, "sources": [{"path": "a.md", "sha256": baseline.sha256(b"original")}]}
        with patch.object(baseline, "git_bytes", return_value=b"changed"):
            with self.assertRaisesRegex(ValueError, "frozen corpus source differs"):
                baseline.documents(source)

    def test_source_path_may_not_escape_frozen_tree(self):
        for revision, path in [("HEAD", "a.md"), ("a" * 40, "../outside.md"), ("a" * 40, "/outside.md")]:
            with self.assertRaisesRegex(ValueError, "invalid fixed source identity"):
                baseline.git_bytes(revision, path)

    def test_retained_ranking_binds_original_source_bytes(self):
        text = "an independent anchor"
        corpus = {"revision": "a"*40, "sources": [], "tasks": [{
            "id": "q1", "question": "Which anchor?", "split": "development",
            "required_evidence": [{"role": "definition", "path": "source.txt", "anchor": "anchor"}],
        }]}
        doc = {"id": "source.txt:1", "path": "source.txt", "text": text}
        hit = {"id": doc["id"], "path": doc["path"], "text_sha256": baseline.sha256(text.encode())}
        grade = {"role_recall": 1.0, "all_roles": True, "ndcg": 1.0, "roles_hit": [True]}
        row = {**corpus["tasks"][0], "hits": [hit], "at_5": grade, "at_10": grade}
        receipt = {"source_revision": corpus["revision"], "sources": [], "documents": 1, "tasks": [row]}
        with patch.object(baseline, "documents", return_value=[doc]):
            self.assertEqual(baseline.regrade(corpus, receipt), 1)
            hit["text_sha256"] = "0"*64
            with self.assertRaisesRegex(ValueError, "source bytes"):
                baseline.regrade(corpus, receipt)


if __name__ == "__main__":
    unittest.main()
