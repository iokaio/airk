# SPDX-License-Identifier: Apache-2.0
"""Model-free checks for the evidence required before a paid 4B comparison."""

import hashlib
import json
from contextlib import redirect_stdout
from decimal import Decimal
from io import StringIO
from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from heron_4b_broker import MODEL_SHA
from study_series import collection_label, four_b_reference, run_series


def encoded(value):
    return json.dumps(value, sort_keys=True).encode()


def digest(data):
    return hashlib.sha256(data).hexdigest()


class FourBAdmissionTests(unittest.TestCase):
    def setUp(self):
        # All receipt bytes are in memory. No fixture, service or actor is launched.
        root = Path.cwd() / "synthetic-4b"
        self.proof_path = root / "proof.json"
        self.task = root / "task.json"
        self.args = SimpleNamespace(study_4b_proof=self.proof_path, snapshots=root / "snapshots",
                                    series=root / "series", airkctl=root / "airkctl",
                                    heron_fixture=root / "fixture")
        task_id = "servicewire-rank-a17"
        tree = digest(b"source tree")
        self.files = {self.task: encoded({"id": task_id}), self.args.airkctl: b"binary",
                      root / "native-receipt.json": b"native seal",
                      self.args.snapshots / task_id / "solver.json": b"solver"}
        proof = {"schema": "airk.private.heron-4b-proof/1", "qualified": True, "task_id": task_id,
                 "task_sha256": digest(self.files[self.task]), "solver_sha256": digest(b"solver"),
                 "tree_sha256": tree, "native_seal_sha256": digest(b"native seal"),
                 "binary_sha256": digest(b"binary"), "fixture": str(self.args.heron_fixture),
                 "model_sha256": MODEL_SHA, "arms": {}, "prepared": {}, "serving": {}}
        profiles, requests = {}, {}
        target = "src/Source.cs"
        target_hash = digest(b"source")
        for arm in ("study-no4b", "study-4b"):
            settings = digest(arm.encode())
            profiles[arm] = {"settings_digest": settings}
            proof["prepared"][arm] = {
                "ok": True, "profile": arm, "root": str(self.args.series / f"{task_id}.{arm}.r1" / "work"),
                "binding": arm, "publication": "airk-r1:" + "a" * 32 + ":6:" + "a" * 64,
                "revision": "airk-r1:" + "a" * 32 + ":6:" + "a" * 64, "settings_digest": settings,
                "trace_level": "summary", "map_enabled": False, "map_budget_scale": 1.0,
                "covering_enabled": True, "covering_on_read": True, "related_enabled": False,
            }
            publication = proof["prepared"][arm]
            current = "airk-r1:" + "a" * 32 + ":8:" + "b" * 64
            name = f"{task_id}.{arm}.r1"
            proof["serving"][arm] = {**publication, "publication": current, "revision": current,
                                     "registration_publication": publication["publication"], "index": "native-id",
                                     "readiness": {"index_state": "available", "discovery": {"state": "ready"},
                                                   "read_scope": {"source": "named", "index_ids": ["native-id"]},
                                                   "semantic": {"state": "ready", "completed_artifacts": 5, "selected_artifacts": 5}},
                                     "publication_observation": {"model_requested": False, "target_sha256": target_hash,
                                     "selector": "Owned additional " + collection_label(name), "stdout_sha256": "a" * 64}}
            requests[arm] = {"input": {"index": "native-id", "root": publication["root"],
                                       "target": target, "target_hash": target_hash, "publication": current}}
            modeled = arm == "study-4b"
            order = ["beta", "alpha"] if modeled else ["alpha", "beta"]
            addition = "Representative test: " + order[0]
            proof["arms"][arm] = {
                "settings_digest": settings, "candidates": ["alpha", "beta"], "ordered": order, "selected": order[0],
                "clues": "FindWidget", "addition": addition, "addition_sha256": digest(addition.encode()),
                "source": "study-4b" if modeled else "literal", "reason": "applied" if modeled else "study_control",
                "binding": arm, "model": None,
            }
        self.files[self.args.heron_fixture / "ready.json"] = encoded({"profiles": profiles})
        admission = encoded({"case_id": "a17", "prepared": proof["prepared"], "serving": proof["serving"],
                             "target": target, "target_hash": target_hash})
        serving = encoded({"admission_sha256": digest(admission), "serving": proof["serving"]})
        self.files[root / "serving.json"] = serving
        proof["serving_sha256"] = digest(serving)
        capture = encoded({"admission_sha256": digest(admission), "requests": requests, "serving_sha256": digest(serving)})
        scores = encoded({"admission_sha256": digest(admission), "capture_sha256": digest(capture),
                          "ordered": ["beta", "alpha"], "original": ["alpha", "beta"]})
        self.files.update({root / "admission.json": admission, root / "capture.json": capture,
                           root / "scores.json": scores})
        proof.update(admission_sha256=digest(admission), score_receipt_sha256=digest(scores))
        proof["arms"]["study-4b"]["model"] = {"model": "Qwen3-Reranker-4B", "model_sha256": MODEL_SHA,
                                              "receipt_sha256": digest(scores), "binding": "study-4b"}
        self.files[self.proof_path] = encoded(proof)
        self.enterContext(patch.object(Path, "read_bytes", autospec=True, side_effect=self.files.__getitem__))
        self.enterContext(patch("heron_g1_hook_replay.tree_hash", return_value=tree))

    def reference(self):
        return four_b_reference(self.args, self.task, 1)

    def test_sealed_pair_admitted(self):
        self.assertEqual(self.reference()["sha256"], digest(self.files[self.proof_path]))

    def test_rejects_changed_inputs_and_each_sibling_receipt(self):
        for path in (self.task, self.args.airkctl, self.proof_path.with_name("native-receipt.json"),
                     self.proof_path.with_name("admission.json"), self.proof_path.with_name("capture.json"),
                     self.proof_path.with_name("scores.json"), self.proof_path.with_name("serving.json")):
            with self.subTest(path=path.name), patch.dict(self.files, {path: self.files[path] + b" "}):
                with self.assertRaises(ValueError):
                    self.reference()

    def test_rejects_decisions_that_disagree_with_the_scored_request(self):
        cases = [
            ("study-4b", {"selected": "outside-candidates"}),
            ("study-no4b", {"selected": "beta"}),
            ("study-4b", {"ordered": ["alpha", "beta"], "selected": "alpha"}),
            ("study-no4b", {"ordered": ["alpha", "alpha"]}),
            ("study-4b", {"candidates": ["beta", "alpha"]}),
            ("study-4b", {"binding": "different-native-event"}),
        ]
        for arm, change in cases:
            with self.subTest(arm=arm, change=change):
                proof = json.loads(self.files[self.proof_path])
                proof["arms"][arm].update(change)
                with patch.dict(self.files, {self.proof_path: encoded(proof)}), self.assertRaises(ValueError):
                    self.reference()

    def test_fresh_pair_reserves_both_arms_before_any_launch(self):
        args = self.args
        args.tasks, args.arms = [self.task], ["study-no4b", "study-4b"]
        args.heron_part = args.first_repeat = args.repeats = 1
        args.reserve_per_session, args.ceiling = Decimal("1"), Decimal("25")
        args.repos = args.series.parent / "repos"
        task = {"id": "servicewire-rank-a17", "repository": "ServiceWire"}
        self.enterContext(patch.object(Path, "read_text", return_value=json.dumps(task)))
        self.enterContext(patch.object(Path, "exists", return_value=False))
        self.enterContext(patch.object(Path, "is_file", return_value=False))
        self.enterContext(patch("study_series.four_b_reference", return_value={"sha256": "test"}))
        actor = self.enterContext(patch("study_series.run", side_effect=AssertionError("unexpected actor")))
        with patch("study_series.phase_spend", return_value=Decimal("23.01")), redirect_stdout(StringIO()):
            self.assertEqual(run_series(args, checked=True), 2)
        # An exact two-arm balance passes budget admission and reaches the next independent gate.
        with patch("study_series.phase_spend", return_value=Decimal("23.00")):
            with self.assertRaisesRegex(ValueError, "prepare and freeze"):
                run_series(args, checked=True)
        actor.assert_not_called()

    def test_rejects_cross_profile_publication_and_unqualified_proof(self):
        for mutate in (lambda p: p.update(qualified=False),
                       lambda p: p["prepared"]["study-4b"].update(profile="study-no4b"),
                       lambda p: p["arms"]["study-4b"].update(addition="changed")):
            proof = json.loads(self.files[self.proof_path])
            mutate(proof)
            with patch.dict(self.files, {self.proof_path: encoded(proof)}), self.assertRaises(ValueError):
                self.reference()


if __name__ == "__main__":
    unittest.main()
