# SPDX-License-Identifier: Apache-2.0
"""Verify complete local cache inventories and reject damaged or missing inputs."""
import hashlib
from pathlib import Path
import runpy
import tempfile
import unittest


PROVISION = runpy.run_path(str(Path(__file__).parents[1] / "provision-local-model.py"))


class ModelProvisioningTests(unittest.TestCase):
    def test_model_cache_requires_every_byte_and_the_exact_manifest(self):
        data = {"model.fp16.safetensors": b"fixture weights", "tokenizer.json": b"{}"}
        rows = {name: {"bytes": len(value), "sha256": hashlib.sha256(value).hexdigest()}
                for name, value in data.items()}
        manifest = {"fixture": 1}
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            (directory / "model.json").write_bytes(b'{"fixture":1}')
            for name, value in data.items():
                (directory / name).write_bytes(value)
            verify = lambda: PROVISION["verify"](directory, rows, manifest)
            verify()
            for name, changed in (("tokenizer.json", b"[]"), ("model.fp16.safetensors", b""),
                                  ("model.json", b'{"fixture":0}')):
                path = directory / name
                original = path.read_bytes()
                path.write_bytes(changed)
                with self.subTest(name=name), self.assertRaises(ValueError):
                    verify()
                path.write_bytes(original)
            (directory / "extra").touch()
            with self.assertRaises(ValueError):
                verify()
            (directory / "extra").unlink()
            (directory / "tokenizer.json").unlink()
            with self.assertRaises(ValueError):
                verify()

    def test_missing_cache_fails_without_publisher_inputs(self):
        with tempfile.TemporaryDirectory() as temporary:
            cache = Path(temporary)
            with self.assertRaisesRegex(ValueError, "Missing model cache entry"):
                PROVISION["provision"](cache)
            self.assertEqual(list(cache.iterdir()), [])
