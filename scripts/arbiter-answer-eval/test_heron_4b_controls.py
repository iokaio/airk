# SPDX-License-Identifier: Apache-2.0
"""Independent controls for matching native abstentions, resumption and optional switch isolation."""
import os
from argparse import Namespace
from pathlib import Path
import unittest
from unittest.mock import Mock, patch

import heron_4b_controls as controls


class NaturalControlTests(unittest.TestCase):
    def test_missing_receipts_capture_score_default_then_optional(self):
        args = Namespace(natural=Path("private/four-case-literal-r2"), heron=Path("private"),
                         fixture=Path("host"), airkctl=Path("tool"), scorer=Path("scorer"))
        calls = []
        def observe(label):
            def call(args):
                calls.append((label, os.environ.get("AIRK_STUDY_4B_SECOND_HINT"), args.action))
            return call
        with patch.dict(os.environ, AIRK_STUDY_4B_SECOND_HINT="1"), \
                patch.object(Path, "resolve", lambda p, strict: p), patch.object(Path, "exists", return_value=False), \
                patch.multiple(controls, capture=observe("capture"), score=observe("score"), model_replay=observe("replay")):
            controls.complete_natural(args)
        self.assertEqual(calls, [("capture", None, "ambiguity"), ("score", None, "ambiguity"),
                                 ("replay", None, "baseline"), ("replay", "1", "ambiguity")])

    def test_no_clues_retains_literal_order_with_no_model_request(self):
        args = Namespace(output=Path("private"), scorer=Path("scorer"))
        cases = ("one", "two", "three", "four")
        def read(path):
            if path.name == "admission.json":
                return {"native_seal": "frozen"}
            key = path.name.split("-")[0]
            return {"case": key, "admission_sha256": "admitted", "abstention": "no_clues", "request": None,
                    "literal": {"reason": "no_clues", "candidates": ["second", "first"], "ordered": ["second", "first"]}}
        scorer, write = Mock(), Mock()
        with patch.object(Path, "exists", return_value=False), patch.multiple(
                controls, CASES=cases, file_hash=lambda _: "admitted", checked=read, scoring=scorer, publish=write):
            controls.score(args)
        scorer.assert_not_called()
        rows = write.call_args.args[1]["rows"]
        self.assertEqual([r["case"] for r in rows], list(cases))
        for row in rows:
            self.assertEqual(row["literal_order"], ["second", "first"])
            self.assertIsNone(row["model_order"])
            self.assertIsNone(row["score_sha256"])
