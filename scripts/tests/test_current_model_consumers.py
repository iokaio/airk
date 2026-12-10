# SPDX-License-Identifier: Apache-2.0
"""Current consumers follow Rust-emitted policy; no inference or native launch."""
import copy
import importlib.util
import json
from pathlib import Path
import subprocess
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

ROOT = Path(__file__).resolve().parents[2]


def load(name):
    path = ROOT / 'scripts' / (name + '.py')
    specification = importlib.util.spec_from_file_location(name.replace('-', '_'), path)
    module = importlib.util.module_from_spec(specification)
    specification.loader.exec_module(module)
    return module


POLICY, CLIENTS = load("model-policy"), load("check-service-clients")
CURRENT_SMOKE = json.loads((ROOT / "fixtures/split/receipts/build_receipt_3.json").read_bytes())["base"]["embedded_model_smoke"]
CURRENT_SMOKE["scorer"]["catalog_sha256"] = "11fda88493ae1529048e83772474879f99bdbe958d48e6c6ed1ac459e69123a7"


class CurrentModelConsumers(unittest.TestCase):
    def test_contract_fixture_is_bound_to_both_current_catalogs(self):
        self.assertIs(POLICY.verify_model_smoke(CURRENT_SMOKE), CURRENT_SMOKE)
        self.assertEqual(POLICY.approved_engine(CURRENT_SMOKE["profile"]), "candle-cpu")

    def test_failure_propagates_through_policy_and_the_packager(self):
        builder = load("build-service-runtime")
        mutations = {"engine": "foreign", "candle_version": "0.10.0", "dimensions": True,
                     "schema": 1, "source": "ambient", "weight_sha256": "0" * 64,
                     "profile": "unknown", "repeat_equal": False, "pipeline_digest": "bad"}
        reports = [{**CURRENT_SMOKE, field: value} for field, value in mutations.items()]
        reports.extend({k: v for k, v in CURRENT_SMOKE.items() if k != field} for field in CURRENT_SMOKE)
        for field, value in {"model": "other", "revision": "0" * 40, "catalog_sha256": "0" * 64,
                             "profile_sha256": "bad", "logit": True, "unexpected": None}.items():
            report = copy.deepcopy(CURRENT_SMOKE)
            report["scorer"][field] = value
            reports.append(report)
        for candidate in reports:
            with self.subTest(candidate=candidate):
                with self.assertRaises(ValueError):
                    POLICY.verify_model_smoke(candidate)
                with patch.object(builder.subprocess, "check_output", return_value=json.dumps(candidate)):
                    with self.assertRaisesRegex(RuntimeError, "smoke contract differs"):
                        builder.verify_model_smoke(Path("owned"), "linux", "1.9.0")

    def test_native_qualifier_checks_frozen_reference_before_running_both_cpu_cases(self):
        qualifier = load("qualify-local-model")
        with patch.object(qualifier.subprocess, "run") as execute:
            qualifier.qualify(Path("cache"))
        reference, verify_cache, forward = execute.call_args_list
        self.assertIn("fixtures/inference-reference", reference.args[0])
        self.assertIn("scripts/provision-local-model.py", verify_cache.args[0])
        self.assertIn("minilm_fidelity_against_all_frozen_windows_vectors", forward.args[0][-1])
        self.assertIn("bundled_minilm_is_normalized_bounded_and_batch_independent", forward.args[0][-1])
        self.assertEqual(forward.kwargs["env"]["AIRK_BUNDLED_MODEL_DIR"], "cache")
        self.assertTrue(all(call.kwargs["check"] for call in execute.call_args_list))

    def test_actual_client_consumer_uses_policy_without_changing_probe_or_timeout(self):
        binary = Mock()
        binary.with_name.return_value.exists.return_value = False
        fixture = SimpleNamespace(single_image=True, binary=binary,
                                  service_run=Mock(return_value=subprocess.CompletedProcess(
                                      [], 0, json.dumps(CURRENT_SMOKE), '')),
                                  assert_alive=Mock())
        self.assertEqual(CLIENTS.inference_worker_clean_exit(fixture), CURRENT_SMOKE)
        fixture.service_run.assert_called_once_with('--verify-model-smoke', check=False, timeout=120, selector=False)
        fixture.assert_alive.assert_called_once_with()
        fixture.assert_alive.reset_mock()
        fixture.service_run.return_value.stdout = json.dumps({**CURRENT_SMOKE, 'engine': 'unapproved-engine'})
        with self.assertRaises(AssertionError):
            CLIENTS.inference_worker_clean_exit(fixture)
        fixture.assert_alive.assert_not_called()

if __name__ == '__main__':
    unittest.main()
