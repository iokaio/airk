# SPDX-License-Identifier: Apache-2.0
"""Real loopback HTTP benchmark transport with mocked native endpoint discovery."""
from concurrent.futures import ThreadPoolExecutor
import copy
import importlib.util
import json
from pathlib import Path
from types import SimpleNamespace
import tempfile
import unittest
from unittest.mock import patch

import test_http_fixture as LOOPBACK

SPEC = importlib.util.spec_from_file_location("benchmark_https", Path(__file__).parents[1] / "benchmark-mcp-investigation.py")
BENCH = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(BENCH)


class BenchmarkHttpsTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        LOOPBACK.ActualHttpFixtureTests.setUpClass()

    @classmethod
    def tearDownClass(cls):
        LOOPBACK.ActualHttpFixtureTests.tearDownClass()

    def test_actual_http_concurrent_requests_and_one_session_delete_without_frontend(self):
        fixture = LOOPBACK.ActualHttpFixtureTests()
        with fixture.server() as (connection, observed):
            config = {"transport": "https", "control": str(fixture.root), "expected_version": "1.8.14",
                      "scope": {"index_ids": ["i"]}}
            with patch.object(BENCH, "discover_https", return_value=connection), patch.object(BENCH.subprocess,"Popen",side_effect=AssertionError("no frontend process")):
                with BENCH.Session(config, 5, prime_status=False) as session:
                    before = session.tx_bytes, session.rx_bytes
                    with ThreadPoolExecutor(max_workers=2) as pool:
                        replies = list(pool.map(lambda _:session.request("ping",{}), range(4)))
                    self.assertTrue(all(reply[0]["fixture"] for reply in replies))
                    self.assertTrue(all(reply[1]["request_bytes"] > 0 and reply[1]["response_bytes"] > 0 for reply in replies))
                    self.assertEqual(session.tx_bytes-before[0],sum(reply[1]["request_bytes"] for reply in replies))
                    self.assertEqual(session.rx_bytes-before[1],sum(reply[1]["response_bytes"] for reply in replies))
                self.assertTrue(session.cleanup["http_session_delete"])
                self.assertFalse(session.cleanup["frontend_process_created"])
                self.assertGreaterEqual(session.cleanup["owned_tls_connections"],2)
            self.assertEqual(sum(method == "DELETE" for method,_ in observed),1)
            self.assertEqual(sum(method == "initialize" for method,_ in observed),1)
            self.assertEqual(sum(method == "ping" for method,_ in observed),4)
            self.assertTrue(all(header is None for _, header in observed))

    def test_case_authority_is_narrowed_without_mutating_original(self):
        config = {"transport": "https", "scope": {"index_ids": ["i1", "i2"]}}
        original = copy.deepcopy(config)
        narrowed = BENCH.configuration_for_case(config, {"index_ids": ["i1"]})
        self.assertEqual(config, original)
        self.assertEqual(narrowed, {"transport": "https", "scope": {"index_ids": ["i1"]}})
        for case in ({"index_ids": ["outside"]}, {"index_ids": ["i1", "outside"]}, {"index_ids": []}):
            with self.subTest(case=case), self.assertRaisesRegex(ValueError, "case_widens"):
                BENCH.configuration_for_case(config, case)

    def test_modern_configuration_rejects_embedded_secret_and_mixed_stdio(self):
        config = {"schema": 3, "transport": "https", "args": [], "route": "isolated-approved-runtime",
                  "control": str(LOOPBACK.ActualHttpFixtureTests.root), "scope": {"index_ids": ["i"]}}
        self.assertEqual(BENCH.modern_configuration(config, combined=True), config)
        for delta in ({"headers": {"Authorization": "PRIVATE_DUMMY"}}, {"args": ["mcp"]},
                      {"scope": {"index_set_ids": ["s"]}}, {"connections_file": "obsolete-roster.json"}):
            with self.subTest(delta=delta), self.assertRaises(ValueError):
                BENCH.modern_configuration({**config, **delta}, combined=True)

    def test_native_endpoint_discovery_is_read_only_and_checks_exact_identity(self):
        with tempfile.TemporaryDirectory() as folder:
            control = Path(folder).resolve()
            endpoint = {"service_instance": "native-owner", "user": "fixture", "namespace": "native-namespace",
                        "executable_sha256": "native-image"}
            health = {"instance": "native-owner", "user": "fixture", "catalog_clock": {"namespace": "native-namespace"},
                      "executable_sha256": "native-image"}
            config = {"command": "native-fixture", "control": str(control), "scope": {"index_ids": ["i"]}}
            original = copy.deepcopy(config)

            def run(command, **kwargs):
                self.assertEqual(command, ["native-fixture", "service", "rpc", "--runtime-dir", str(control), "--stdin"])
                self.assertEqual(json.loads(kwargs["input"]), "health")
                self.assertGreater(kwargs["timeout"], 0)
                return SimpleNamespace(returncode=0, stdout=json.dumps({"status": "health", "observation": health}).encode())

            with patch.object(BENCH.subprocess, "run", side_effect=run) as observed, \
                    patch.object(BENCH.http_fixture, "read_endpoint", return_value=endpoint) as read:
                self.assertEqual(BENCH.discover_https(config, 5), endpoint)
                observed.assert_called_once()
                read.assert_called_once_with(str(control))
                self.assertEqual(config, original)
                for field in ("service_instance", "user", "namespace", "executable_sha256"):
                    read.return_value = {**endpoint, field: "different"}
                    with self.subTest(field=field), self.assertRaisesRegex(ValueError, "authenticated native service"):
                        BENCH.discover_https(config, 5)
            self.assertEqual(list(control.iterdir()), [])


if __name__ == "__main__":
    unittest.main()
