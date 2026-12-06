# SPDX-License-Identifier: Apache-2.0
"""Decision 76 Windows producer receipt checks and staging."""

import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location(
    "windows_cuda_package", ROOT / "scripts/workbench-scoring/windows_cuda_package.py")
PACKAGE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(PACKAGE)


def sha(data):
    return hashlib.sha256(data).hexdigest()


class Decision76ReceiptTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        base = Path(self.temp.name)
        aggregate = base / "aggregate"
        aggregate.mkdir()
        (aggregate / "onnxruntime.lib").write_bytes(b"!<arch>\nstatic core")
        self.roster = base / "payload"
        self.roster.mkdir()
        payload = {
            "airk-cuda-runtime.json": b"{}",
            "airk-cuda-build-provenance.json": b"{\"p\":1}",
            "onnxruntime_providers_cuda.dll": b"MZ signed cuda",
            "onnxruntime_providers_shared.dll": b"MZ signed shared",
        }
        for name, data in payload.items():
            (self.roster / name).write_bytes(data)
        receipt = {
            "schema": PACKAGE.SCHEMA,
            "descriptor": {"name": "airk-cuda-runtime.json", "sha256": sha(b"{}")},
            "static_core_build": "1" * 64,
            "environment": {"LIBONNXRUNTIME_NO_PKG_CONFIG": "1", "ORT_SKIP_DOWNLOAD": "1",
                            "ORT_PREFER_DYNAMIC_LINK": "0", "ORT_LIB_PROFILE": "Release",
                            "ORT_LIB_LOCATION": str(aggregate)},
            "static_archive": {"name": "onnxruntime.lib", "sha256": sha(b"!<arch>\nstatic core")},
            "files": {name: sha(data) for name, data in sorted(payload.items())},
            "activation": False, "qualification": False,
        }
        self.receipt = base / "payload-receipt.json"
        self.receipt.write_text(json.dumps(receipt), encoding="utf-8")

    def tearDown(self):
        self.temp.cleanup()

    def pin(self):
        return sha(self.receipt.read_bytes())

    def test_verified_receipt_stages_the_exact_roster(self):
        receipt = PACKAGE.verify_receipt(self.receipt, self.pin())
        staging = Path(self.temp.name) / "staging"
        staging.mkdir()
        self.assertEqual(PACKAGE.stage(receipt, staging), receipt["files"])
        self.assertEqual(sorted(p.name for p in staging.iterdir()), sorted(receipt["files"]))
        with self.assertRaises(RuntimeError):
            PACKAGE.stage(receipt, staging)

    def test_receipt_pin_and_roster_changes_refuse(self):
        with self.assertRaises(RuntimeError):
            PACKAGE.verify_receipt(self.receipt, "0" * 64)
        pin = self.pin()
        (self.roster / "onnxruntime_providers_cuda.dll").write_bytes(b"MZ substituted")
        with self.assertRaises(RuntimeError):
            PACKAGE.verify_receipt(self.receipt, pin)

    def test_extra_roster_file_refuses(self):
        pin = self.pin()
        (self.roster / "cudnn64_9.dll").write_bytes(b"vendor image")
        with self.assertRaises(RuntimeError):
            PACKAGE.verify_receipt(self.receipt, pin)

    def test_cmake_options_require_the_static_cuda_settings(self):
        cache = Path(self.temp.name) / "CMakeCache.txt"
        cache.write_text("\n".join([
            "onnxruntime_USE_CUDA:BOOL=ON", "onnxruntime_BUILD_SHARED_LIB:BOOL=OFF",
            "onnxruntime_BUILD_CUDA_EP_AS_PLUGIN:BOOL=OFF", "CMAKE_CUDA_ARCHITECTURES:STRING=86-real;86-virtual",
            "onnxruntime_USE_MEMORY_EFFICIENT_ATTENTION:BOOL=ON", "onnxruntime_USE_FLASH_ATTENTION:BOOL=OFF",
            "CMAKE_BUILD_TYPE:STRING=Release"]), encoding="utf-8")
        options = {row["name"]: row["value"] for row in PACKAGE.cmake_options(cache)}
        self.assertEqual(options["CMAKE_CUDA_ARCHITECTURES"], "86-real;86-virtual")
        cache.write_text("onnxruntime_USE_CUDA:BOOL=ON\n", encoding="utf-8")
        with self.assertRaises(ValueError):
            PACKAGE.cmake_options(cache)


if __name__ == "__main__":
    unittest.main()
