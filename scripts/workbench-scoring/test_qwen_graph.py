# SPDX-License-Identifier: Apache-2.0
"""Small, independent checks for packing and the external-data graph ABI."""

from contextlib import ExitStack
import io
import unittest

import numpy as np
import onnx
from onnx import TensorProto as T

from qwen_graph import Graph, pack, render


class MemoryOutput:
    """Capture the graph envelope without writing a checkpoint or weight parts."""

    def __init__(self):
        self.graph = None

    def __truediv__(self, filename):
        raise AssertionError(f"unexpected file in graph-envelope test: {filename}")


class CaptureGraph(Graph):
    def initializer(self, name, array):
        if np.asarray(array).nbytes >= 65536:
            # Only the fixed-size constants are large in the tiny graph.
            self.tensors.append(onnx.numpy_helper.from_array(array, name))
            return name
        return super().initializer(name, array)

    def save(self):
        return self


class TestScoringGraph(unittest.TestCase):
    def test_w8_stores_real_offsets_and_ties_to_even(self):
        values = np.ones((1, 32), np.float32)
        values[0, :5] = [1, 256, 1.5, 2.5, 3.5]
        packed, scales, offsets = pack(values, 8)
        np.testing.assert_array_equal(packed[0, 0, :5], [0, 255, 0, 2, 2])
        np.testing.assert_array_equal(scales, [[[1.0]]])
        np.testing.assert_array_equal(offsets, [[[1.0]]])

    def test_w8_short_block_uses_zeros_in_stats(self):
        packed, scales, offsets = pack(np.array([[3, 6]], np.float32), 8)
        self.assertEqual(packed.shape, (1, 1, 32))
        np.testing.assert_array_equal(packed[0, 0, :4], [128, 255, 0, 0])
        np.testing.assert_array_equal(offsets, [[[0.0]]])
        self.assertEqual(scales[0, 0, 0], np.float16(6 / 255))

    def test_w4_uses_implicit_midpoint_and_low_nibble_first(self):
        values = np.zeros((2, 32), np.float16)
        values[0, :6] = [-8, 7, -0.5, 0.5, -1.5, 1.5]
        values[1, :4] = [8, -7, -0.5, 0.5]
        packed, scales, offsets = pack(values, 4)
        np.testing.assert_array_equal(scales, [1, -1])
        np.testing.assert_array_equal(packed[0, 0, :4], [0xF0, 0x98, 0xA7, 0x88])
        np.testing.assert_array_equal(packed[1, 0, :3], [0xF0, 0x89, 0x88])
        self.assertIsNone(offsets)

    def test_graph_uses_both_routes_and_one_tied_initializer(self):
        sizes = {
            "model.embed_tokens.weight": (10_000, 4),
            "input_layernorm.weight": (4,), "post_attention_layernorm.weight": (4,),
            "model.norm.weight": (4,), "q_norm.weight": (2,), "k_norm.weight": (2,),
            "q_proj.weight": (4, 4), "k_proj.weight": (2, 4), "v_proj.weight": (2, 4),
            "o_proj.weight": (4, 4), "gate_proj.weight": (8, 4),
            "up_proj.weight": (8, 4), "down_proj.weight": (4, 8),
        }

        def tensors(name, fp32):
            dims = sizes.get(name, sizes.get(".".join(name.split(".")[-2:])))
            return np.ones(dims, dtype=np.float32 if fp32 else np.float16)

        config = {"hidden_size": 4, "num_attention_heads": 2, "num_key_value_heads": 1,
                  "head_dim": 2, "rms_norm_eps": 1e-6, "rope_theta": 1_000_000,
                  "num_hidden_layers": 1}
        for bits in (4, 8):
            with self.subTest(bits=bits), ExitStack() as stack:
                graph = render(CaptureGraph(MemoryOutput(), stack, bits), tensors, config)
                self.assertEqual(sum(n.op_type == "MatMulNBits" for n in graph.nodes), 7 if bits == 4 else 0)
                self.assertEqual(sum(t.name == "model.embed_tokens.weight" for t in graph.tensors), 1)
                self.assertEqual(sum(n.input[0] == "model.embed_tokens.weight" for n in graph.nodes), 2)
                self.assertEqual(graph.nodes[-1].output[0], "scores")
                self.assertEqual(graph.nodes[-1].attribute[0].i, T.FLOAT)
                self.assertEqual({name for n in graph.nodes for name in n.input} & {
                    "input_ids", "attention_mask", "position_ids"
                }, {"input_ids", "attention_mask", "position_ids"})


if __name__ == "__main__":
    unittest.main()
