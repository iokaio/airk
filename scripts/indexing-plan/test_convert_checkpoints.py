# SPDX-License-Identifier: Apache-2.0
from contextlib import nullcontext
import importlib.util
import io
import json
from pathlib import Path
import runpy
import struct
import unittest

spec = importlib.util.spec_from_file_location("convert_checkpoints", Path(__file__).with_name("convert_checkpoints.py"))
converter = importlib.util.module_from_spec(spec)
spec.loader.exec_module(converter)


def envelope(index, payload):
    header = json.dumps(index).encode()
    return struct.pack("<Q", len(header)) + header + payload


class Output:
    def __init__(self):
        self.buffer = io.BytesIO()

    def open(self, mode):
        assert mode == "xb"
        return nullcontext(self.buffer)


class Checkpoints(unittest.TestCase):
    def test_publisher_fetch_and_converter_authenticate_the_same_sources(self):
        fetcher = runpy.run_path(str(Path(__file__).resolve().parents[1] / "model-build-inputs.py"))
        sources = {(s.model, s.name): s for s in fetcher["inventory"]()}
        for model, (repo, revision, size, weight, tokenizer, config, *_) in converter.MODELS.items():
            self.assertEqual(sources[model, "model.safetensors"].size, size)
            for name, digest in (("model.safetensors", weight), ("config.json", config), ("tokenizer.json", tokenizer)):
                source = sources[model, name]
                self.assertEqual((source.repo, source.revision, source.digest), (repo, revision, digest))

    def test_binary16_rounding_and_positions(self):
        integers = struct.pack("<qq", 1, 2**60 + 1)
        values = struct.pack("<fff", 1 + 2**-11, 1 + 3*2**-11, -0.0)
        rows = {"z": {"shape": [3], "dtype": "F32", "data_offsets": [0, 12]},
                "embeddings.position_ids": {"shape": [2], "dtype": "I64", "data_offsets": [12, 28]}}
        out = Output()
        converter.write_weights(envelope(rows, values + integers), out)
        packed = out.buffer.getvalue()
        n, = struct.unpack_from("<Q", packed)
        self.assertEqual(n % 8, 0)
        self.assertEqual(packed[8+n:], integers + bytes.fromhex("003c023c0080"))

    def test_rejects_invalid_spans_and_dtype(self):
        for dtype, shape, bounds in [("F32", [1], [1, 5]), ("F32", [2], [0, 4]),
                                     ("F32", [1], [-1, 3]), ("F16", [2], [0, 4])]:
            with self.subTest(dtype=dtype, bounds=bounds), self.assertRaises(ValueError):
                converter.index(envelope({"w": {"dtype": dtype, "shape": shape, "data_offsets": bounds}}, bytes(4)))

    def test_rejects_nonfinite_weights(self):
        row = {"w": {"dtype": "F32", "shape": [1], "data_offsets": [0, 4]}}
        with self.assertRaises(ValueError):
            converter.write_weights(envelope(row, struct.pack("<f", float("nan"))), Output())
