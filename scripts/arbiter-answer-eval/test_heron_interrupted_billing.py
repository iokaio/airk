# SPDX-License-Identifier: Apache-2.0
"""Model-free checks for the closed predecessor's interrupted-spend reservation."""

from decimal import Decimal
import hashlib
import json
from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import heron_interrupted_billing as interrupted
import study_series as series


def raw(data):
    return json.dumps(data, sort_keys=True).encode()


def digest(data):
    return hashlib.sha256(data).hexdigest()


class InterruptedBilling(unittest.TestCase):
    def setUp(self):
        self.old = Path.cwd() / interrupted.SERIES
        self.new = Path.cwd() / "next-series"
        self.session = self.old / interrupted.SESSION
        self.marker = self.old / interrupted.MARKER
        fixture = Path.cwd() / "native" / "fixture"
        self.stream = self.session / "stream.jsonl"
        self.disk = self.old / interrupted.DISK
        self.scope = self.old / "budget-scope.json"
        self.files = {
            self.old / "stop-after-pair": b"closed", fixture.parent / "native-receipt.json": b"seal",
            self.scope: raw({"phase": 2, "ceiling_usd": "20", "predecessors": []}),
            self.disk: raw({"task": "servicewire-T1", "part": 2, "repeat": 1, "exit_code": -1, "limit_hit": True,
                            "source_start": 500, "source_min": 399, "source_reservation": 100}),
            self.stream: raw({"type": "assistant"}),
            self.old / "settled" / "session.json": b'{"cost_usd":0.12345}',
            self.new / "new" / "session.json": b'{"cost_usd":0.2}',
        }
        self.args = SimpleNamespace(heron_part=2, ceiling=Decimal(20), series=self.new,
                                    heron_fixture=fixture, frozen_predecessor=[self.old, self.old])
        self.enterContext(patch.object(interrupted, "EVIDENCE", {
            name: digest(self.files[self.old / name]) for name in interrupted.EVIDENCE}))
        self.enterContext(patch.object(Path, "is_file", lambda path: path in self.files))
        self.enterContext(patch.object(Path, "exists", lambda path: path in self.files))
        self.enterContext(patch.object(Path, "read_bytes", lambda path: self.files[path]))
        self.enterContext(patch.object(Path, "read_text", lambda path, **kw: self.files[path].decode()))
        self.enterContext(patch.object(Path, "resolve", lambda path, **kw: path))
        self.enterContext(patch.object(Path, "glob", lambda path, pat: [
            p for p in self.files if p.parent.parent == path and p.match(pat)]))
        self.enterContext(patch.object(series, "guard_receipt"))
        def publish(path, content, checked):
            self.assertTrue(checked)
            self.assertEqual(self.files.setdefault(path, raw(content)), raw(content))
        self.enterContext(patch.object(series, "publish", side_effect=publish))
        self.files[self.marker] = raw(interrupted.evidence(self.old))
        self.args.interrupted_marker_sha256 = digest(self.files[self.marker])

    def test_separates_conservative_charge_from_actual_and_freezes_it_once(self):
        self.assertEqual(series.phase_spend(self.args), Decimal("1.32345"))
        self.assertEqual(series.phase_spend(self.args, breakdown=True), (Decimal(".32345"), Decimal(1)))
        predecessor, = json.loads(self.files[self.new / "budget-scope.json"])["predecessors"]
        self.assertEqual([item["session"] for item in predecessor["sessions"]], ["settled"])
        charge, = predecessor["interrupted_reservations"]
        self.assertIsNone(charge["actual_usd"])
        self.assertEqual(charge["reserved_usd"], "1")
        self.assertEqual(charge["marker_sha256"], self.args.interrupted_marker_sha256)

    def test_provider_recovery_requires_exact_scope_and_preserves_the_paid_failure(self):
        b = self.old.parent / interrupted.PROVIDER_SERIES
        raw_scope = raw({"phase": 2, "ceiling_usd": "20", "fixture": str(self.args.heron_fixture),
                         "native_receipt_sha256": "native"})
        inputs = {key: b"fixture" for key in interrupted.PROVIDER_INPUTS}
        inputs["budget-scope.json"] = raw_scope
        inputs["series.jsonl"] = raw({"session": "g4.small-map.r1", "completed": True})
        inputs[interrupted.PROVIDER_SESSION + "/session.json"] = b'{"completed":false,"cost_usd":0.21175}'
        self.files.update({b / k: v for k, v in inputs.items()})
        self.files[b / "g4.small-map.r1/session.json"] = b'{"cost_usd":0.25}'
        self.files[self.old / "series.jsonl"] = raw({"session": "earlier", "completed": True})
        self.args.frozen_predecessor = [self.old, b]
        with patch.object(interrupted, "PROVIDER_INPUTS", {k: digest(v) for k, v in inputs.items()}):
            stamp = interrupted.provider_refusal(b, self.args.heron_fixture, "native")
            self.assertEqual(stamp["settled_usd"], "0.21175")
            self.assertFalse(stamp["graded"])
            self.assertEqual(series.spent([b]), Decimal("0.46175"))
            self.assertEqual(set(interrupted.recovered_rows(self.args)), {"g4.small-map.r1", "earlier"})
            with self.assertRaises(ValueError):
                interrupted.provider_refusal(b, self.args.heron_fixture, "changed")
            with patch.dict(self.files, {b / interrupted.PROVIDER_SESSION / "grade/grade.json": b"{}"}):
                with self.assertRaises(ValueError):
                    interrupted.provider_refusal(b, self.args.heron_fixture, "native")
            with patch.dict(self.files, {b / interrupted.PROVIDER_SESSION / "stream.jsonl": b"changed"}):
                with self.assertRaises(ValueError):
                    interrupted.provider_refusal(b, self.args.heron_fixture, "native")

    def test_provider_retry_requires_the_original_model_task_and_ordered_pair(self):
        args = SimpleNamespace(heron_part=2, model="claude-sonnet-5-5", arms=["small-map", "default-map"])
        interrupted.check_provider_pair(args, "munarium-G4", 2, interrupted.PROVIDER_TASK)
        with self.assertRaises(ValueError):
            interrupted.check_provider_pair(args, "munarium-G4", 2, "different")
        args.arms.reverse()
        with self.assertRaises(ValueError):
            interrupted.check_provider_pair(args, "munarium-G4", 2, interrupted.PROVIDER_TASK)

    def test_abstains_on_mutation_new_receipt_or_another_unsettled_actor(self):
        for path in (self.stream, self.disk, self.scope, self.marker, self.old / "stop-after-pair"):
            with self.subTest(path=path), patch.dict(self.files, {path: self.files[path] + b" "}):
                with self.assertRaises(ValueError):
                    series.phase_spend(self.args)
        for path in (self.session / "session.json", self.session / "result.json",
                     self.old / "other" / "stream.jsonl", self.new / "other" / "stream.jsonl"):
            with self.subTest(path=path), patch.dict(self.files, {path: b"{}"}):
                with self.assertRaises(ValueError):
                    series.phase_spend(self.args)

    def test_requires_independent_pin_original_phase_and_closed_root(self):
        for pin, phase in ((None, 2), ("0" * 64, 2), (self.args.interrupted_marker_sha256, 1)):
            with self.subTest(pin=pin, phase=phase):
                self.args.heron_part, self.args.interrupted_marker_sha256 = phase, pin
                with self.assertRaises(ValueError):
                    series.phase_spend(self.args)
        self.args.heron_part = 2
        del self.files[self.old / "stop-after-pair"]
        with self.assertRaises(ValueError):
            series.phase_spend(self.args)


if __name__ == "__main__":
    unittest.main()
