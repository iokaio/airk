# SPDX-License-Identifier: Apache-2.0
"""Model-free controls for native ordinal evidence and current-4B study admission."""
import copy
import unittest
from unittest.mock import MagicMock, patch

from heron_4b_broker import ARMS, Cache, MODEL, MODEL_SHA, broker, encoded, matchable, scoring
from heron_g1_hook_replay import sha
from heron_ranking import CASES, MODES, assessment, candidate_id


class Ranking(unittest.TestCase):
    def make_focus_arms(self):
        case = CASES[1]
        refs = case[4]
        ids = [candidate_id(case[2], r[0], r[2]) for r in refs]
        project = {"publication": {"publication": "registered"}, "serving": {"publication": "current"}}
        arms = {}
        for mode in MODES:
            audit = {"mode": mode, "source": "off" if mode == "off" else "literal", "model": None,
                     "reason": "no_native_ranking", "candidates": ids, "ordered": ids, "selected": ids[0]}
            arms[mode] = {"test": refs[0][2], "trace": [{"ranking": [audit]}]}
        return case, project, arms

    def test_fallback_is_measured_without_positive_claim(self):
        rows = assessment(*self.make_focus_arms())
        self.assertFalse(rows["qwen"]["actual_native_inference"])
        self.assertEqual(rows["qwen"]["expected_rank"], 2)

    def test_new_native_order_and_model_proof_required(self):
        case, project, arms = self.make_focus_arms()
        a = arms["qwen"]["trace"][0]["ranking"][0]
        native = [c * 64 for c in "abc"]
        a.update(source="qwen", reason="applied", model={"inference_us": 311, "publication": "current",
                 "input_digest": "b" * 64, "native_original_order": native, "native_ranked_order": native,
                 "identity": {k: "e" * 64 for k in ("runtime", "profile", "compiler", "calibration", "task_policy")}})
        self.assertTrue(assessment(case, project, arms)["qwen"]["actual_native_inference"])
        for key, value in (("inference_us", 0), ("publication", "foreign"), ("native_ranked_order", native[1:])):
            changed = copy.deepcopy(arms)
            changed["qwen"]["trace"][0]["ranking"][0]["model"][key] = value
            with self.assertRaises(ValueError):
                assessment(case, project, changed)

    def test_qwen_cannot_invent_candidate_or_select_unrendered_fact(self):
        case, project, arms = self.make_focus_arms()
        arms["literal"]["trace"][0]["ranking"][0]["selected"] = "foreign"
        with self.assertRaises(ValueError):
            assessment(case, project, arms)


class SecondHint(unittest.TestCase):
    def test_predeclared_exact_controls(self):
        from heron_second_hint import decision
        for model, literal, expected in (
            ([3, 3, 1], [0, 0, 0], "exact_model_tie"), ([3, 3, 3], [2, 1, 0], None),
            ([4, 3, 1], [2, 5, 1], "strict_top_two_reversal"), ([4, 3, 1], [5, 2, 1], None),
            ([4, 3, 1], [1, 5, 2], None), ([4, 3, 3], [2, 5, 1], None),
            ([4, 3, 1], [2, 5, 2], None), ([4, 3], [0, 0], None),
            ([4, 3], [0, 1], "strict_top_two_reversal"), ([5], [4], None)):
            with self.subTest(model=model, literal=literal):
                reason, pair = decision(model, literal)
                self.assertEqual(reason, expected)
                self.assertEqual(pair, [0, 1] if expected else [])

    def test_contingent_case_requires_four_current_natural_no_triggers(self):
        from heron_4b_notebook import four_no_triggers
        from heron_second_hint import CRITERION_SHA256
        rows = [{"case": key, "selected_second": None, "assessment": {"criterion_sha256": CRITERION_SHA256,
                 "reason": None, "second": None, "extra_bytes": 0, "repeat_bytes": 0}}
                for key in ("a17", "b42", "c08", "d63")]
        summary = {"native_seal": "fresh", "rows": rows}
        self.assertTrue(four_no_triggers(summary, "fresh"))
        rows[0]["selected_second"] = "second"
        rows[0]["assessment"].update(reason="exact_model_tie", second="second", extra_bytes=42)
        self.assertFalse(four_no_triggers(summary, "fresh"))
        rows[0]["assessment"]["criterion_sha256"] = "changed"
        with self.assertRaises(ValueError):
            four_no_triggers(summary, "fresh")

    def test_same_image_fixture_recovery_and_fresh_readiness_signature(self):
        from heron_4b_notebook import bind_settled_publication, same_candidate
        from inspect import signature
        signature(bind_settled_publication).bind("cli", "control", {}, "name", "path", "hash", wait_seconds=90)
        bins = {n: "a" * 64 for n in ("airk.exe", "airkctl.exe", "agent-hooks-test.exe", "airk-service-fixture.exe")}
        seal = {k: "fixed" for k in ("cargo_lock_sha256", "admin_assets_sha256", "features", "ort_inputs", "model")}
        seal["bins"] = bins
        same_candidate(seal, {**seal, "pid": 172})
        with self.assertRaises(ValueError):
            same_candidate(seal, {**seal, "bins": {**bins, "airk-service-fixture.exe": "b" * 64}})

    def test_invalid_scores_are_never_ambiguity(self):
        from heron_second_hint import decision
        for model, literal in (([float("nan"), 1], [1, 2]), ([1, float("inf")], [1, 2]), ([1], [1, 2])):
            with self.assertRaises(ValueError):
                decision(model, literal)


class FourB(unittest.TestCase):
    def setUp(self):
        self.data = {"target": "Source.cs", "target_hash": "a" * 64, "returned": [9], "clues": "retry",
                     "session": {"session": "new", "client": "claude-code"}, "index": "enrolled",
                     "root": "private", "publication": "r", "candidates": [
                         {"id": "cover-candidate:" + x * 64, "document": x, "test_hash": x * 64} for x in "cd"]}
        self.ids = [r["id"] for r in self.data["candidates"]]
        self.admission = {"intent": "task", "target": "Source.cs", "target_hash": "a" * 64, "returned": [9],
                          "prepared": {a: {"root": "private", "publication": "r", "index": "enrolled"} for a in ARMS}}
        self.result = {"model": MODEL, "model_sha256": MODEL_SHA, "query": "retry", "original": self.ids,
                       "ordered": list(reversed(self.ids)), "scores": [.2, .8], "clipped": 0, "scoring_us": 5,
                       "evidence": matchable(copy.deepcopy(self.data))}
        self.cache = Cache("x" * 64, self.admission, self.result, "a" * 64)

    def request(self, arm):
        return {"schema": "airk.study.4b.request/1", "arm": arm, "input": self.data,
                "binding": sha(encoded(self.data)), "token": "x" * 64}

    def test_real_scoring_call_sends_only_native_clues_and_live_docs(self):
        from qwen_replay_conformance import BLOBS, REVISION
        import json
        identity = {"model": "Qwen/Qwen3-Reranker-4B", "revision": REVISION, "publisher_blobs": BLOBS}
        base = {"verified_model": identity, "instance": "new", "address": "local"}
        path = MagicMock()
        path.read_bytes.return_value = json.dumps(base).encode()
        stats = [{**base, "judgments": n, "clipped": 0} for n in (12, 14)]
        score = MagicMock(return_value=[.7, .2])
        with patch("heron_4b_broker.guard_receipt"), patch("arbiter_judge_service.verified_client", return_value=score), \
                patch("arbiter_judge_service.stats", side_effect=stats):
            result = scoring({"input": self.data, "binding": "x"}, path)
        self.assertEqual(score.call_args.args[1], [("retry", "c"), ("retry", "d")])
        self.assertEqual(result["query"], "retry")
        self.assertNotIn("intent", result)

    def test_broker_capabilities_are_absent_from_actual_actor_env(self):
        from common import clean_child_env
        with patch.dict("os.environ", {"AIRK_STUDY_4B_TOKEN": "test", "AIRK_STUDY_4B_ADDR": "local",
                                       "airk_study_4b_scope_root": "private", "AIRK_STUDY_4B_MODEL_SHA256": "test"}):
            self.assertFalse(any(k.upper().startswith("AIRK_STUDY_4B_") for k in clean_child_env()))

    def test_control_keeps_native_order_only_treatment_gets_rank(self):
        control = self.cache.reply(self.request(ARMS[0]))
        self.assertEqual(control["schema"], "airk.study.4b.miss/1")
        applied = self.cache.reply(self.request(ARMS[1]))
        self.assertEqual(applied["ordered"], self.ids[::-1])
        self.assertEqual(applied["binding"], sha(encoded(self.data)))
        self.assertFalse(any("token" in row for row in self.cache.requests))

    def test_input_identity_changed_means_no_4b(self):
        for k, v in (("index", "another"), ("root", "elsewhere"), ("publication", "wrong"), ("clues", "other"),
                     ("returned", [2]), ("candidates", self.data["candidates"][::-1])):
            original = self.data[k]
            self.data[k] = v
            self.assertEqual(self.cache.reply(self.request(ARMS[1]))["schema"], "airk.study.4b.miss/1")
            self.data[k] = original

    def test_scope_diagnostics_preserve_miss_and_omit_capability_and_clues(self):
        self.data["publication"] = "other"
        response = self.cache.reply(self.request(ARMS[1]))
        self.assertEqual(response["schema"], "airk.study.4b.miss/1")
        with self.assertRaisesRegex(ValueError, "publication"):
            self.cache.observed(1)
        diagnostic = self.cache.rejections[0]
        self.assertEqual(diagnostic["mismatches"], {"publication": {"observed": "other", "expected": "r"}})
        self.assertNotIn("token", diagnostic)
        self.assertNotIn("clues", diagnostic)

    def test_optional_scores_only_reach_the_scoped_model_arm_when_enabled_at_startup(self):
        for switch, enabled in (("", False), ("0", False), ("true", False), ("1", True)):
            with self.subTest(switch=switch):
                with patch.dict("os.environ", {"AIRK_STUDY_4B_SECOND_HINT": switch}):
                    cache = Cache("x" * 64, self.admission, self.result, "a" * 64)
                control = cache.reply(self.request("study-no4b"))
                modeled = cache.reply(self.request("study-4b"))
                self.assertNotIn("scores", control)
                self.assertEqual("scores" in modeled, enabled)
                if enabled:
                    self.assertEqual(modeled["scores"], [.2, .8])

    def test_loopback_exchange_rebinds_for_the_next_study_stage(self):
        import json
        import socket
        with socket.socket() as provisional:
            provisional.bind(("127.0.0.1", 0))
            address = provisional.getsockname()
        env = {"AIRK_STUDY_4B_ADDR": f"{address[0]}:{address[1]}", "AIRK_STUDY_4B_TOKEN": "a" * 64,
               "AIRK_STUDY_4B_MODEL_SHA256": MODEL_SHA}
        with patch.dict("os.environ", env):
            for arm in ARMS:
                with broker(self.admission, self.result, "a" * 64) as cache:
                    with socket.create_connection(address, timeout=2) as connection:
                        req = dict(self.request(arm), token=env["AIRK_STUDY_4B_TOKEN"])
                        connection.sendall(encoded(req) + b"\n")
                        with connection.makefile("rb") as response:
                            row = json.loads(response.readline())
                    self.assertEqual(row["binding"], req["binding"])
                    self.assertEqual(len(cache.requests), 1)
                    self.assertEqual("ordered" in row, arm == "study-4b")

    def test_corrupt_binding_and_injected_order_rejected(self):
        req = self.request(ARMS[1])
        req["binding"] = "0" * 64
        with self.assertRaises(ValueError):
            self.cache.reply(req)
        self.result["ordered"] = ["unverified", self.ids[0]]
        with self.assertRaises(ValueError):
            Cache("x" * 64, self.admission, self.result, "a" * 64)


if __name__ == "__main__":
    unittest.main()
