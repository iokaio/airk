# SPDX-License-Identifier: Apache-2.0
"""Check both release-input weights against independent conversion receipts."""
from pathlib import Path
import runpy
import unittest


class CheckpointInputs(unittest.TestCase):
    def test_offline_cache_pins_both_converted_checkpoints(self):
        owner = runpy.run_path(str(Path(__file__).parents[1] / "provision-local-model.py"))
        assets = {
            f"{profile}/{name}": (row["bytes"], row["sha256"])
            for _, profile, rows, _ in owner["inventory"]()
            for name, row in rows.items()
        }
        weights = {name: facts for name, facts in assets.items() if name.endswith(".safetensors")}
        self.assertEqual(weights, {
            "minilm-l6-v2-candle-fp16-v1/model.fp16.safetensors": (
                45441912, "e0d20df3bf952fe167a1d822e435f1d8d7a63f13e1f8c33cc3881ae1d707dfb0"),
            "gte-reranker-modernbert-base/model.fp16.safetensors": (
                299225378, "901033a8ca704cbed3c715a6011d8b474380cd110534445d6d51cf11dd85ddd1"),
        })
        self.assertEqual({name.split("/")[1] for name in assets}, {
            "model.fp16.safetensors", "tokenizer.json", "config.json", "NOTICE.md", "LICENSE", "LICENSE-Apache-2.0.txt",
        })
