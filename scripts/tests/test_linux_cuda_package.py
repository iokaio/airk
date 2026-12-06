# SPDX-License-Identifier: Apache-2.0
"""GNU file and linker verification controls for the CUDA product packaging consumer."""
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import sys
import tempfile
import time
import unittest

SPEC = importlib.util.spec_from_file_location("airk_linux_package", Path(__file__).parents[1] / "cuda-linux-package.py")
package = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(package)


@unittest.skipUnless(sys.platform == "linux", "requires genuine Linux file and ELF metadata")
class NativeFileControls(unittest.TestCase):
    def test_authenticates_exact_regular_bytes_and_rejects_digest_and_size_changes(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw).resolve()
            path = root / "held.elf"
            data = b"standalone Linux package file test"
            path.write_bytes(data)
            expected = hashlib.sha256(data).hexdigest()
            deadline = time.monotonic() + 10
            self.assertEqual(package.read_file(path, expected, len(data), deadline, expected_bytes=len(data)), len(data))
            with self.assertRaisesRegex(ValueError, "size differs"):
                package.read_file(path, expected, len(data), deadline, expected_bytes=len(data) - 1)
            with self.assertRaisesRegex(ValueError, "changed"):
                package.read_file(path, "1" * 64, len(data), deadline)
            alias = root / "alias"
            alias.symlink_to(path)
            with self.assertRaisesRegex(ValueError, "noncanonical"):
                package.read_file(alias, expected, len(data), deadline)
            os.link(path, root / "hardlink")
            with self.assertRaisesRegex(ValueError, "ownership, type or size"):
                package.read_file(path, expected, len(data), deadline)

    def test_actual_linux_image_without_required_runtime_exports_is_refused(self):
        with self.assertRaisesRegex(ValueError, "four actual same-image"):
            package.verify_linked_image(Path("/usr/bin/true").resolve(strict=True))

    def test_projection_cannot_name_a_file_outside_runtime(self):
        for value in ("../lib.so", "/usr/lib/lib.so", "name/../lib.so", r"dir\lib.so", "./file"):
            with self.subTest(value=value), self.assertRaises(ValueError):
                package.relative(value)

    def test_projection_refuses_shipping_an_nvidia_library(self):
        # Decision 76: CUDA and cuDNN are machine prerequisites, never package files.
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw).resolve()
            runtime = root / "runtime"
            runtime.mkdir()
            names = {"airk-cuda-runtime.json": b"{}", "libonnxruntime_providers_shared.so": b"s",
                     "libonnxruntime_providers_cuda.so": b"c", "libcudart.so.12": b"vendor"}
            rows = []
            for name, data in names.items():
                (runtime / name).write_bytes(data)
                rows.append({"name": name, "bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()})
            sha = lambda data: hashlib.sha256(data).hexdigest()
            core = "2" * 64
            request = root / "request.json"
            request.write_bytes(b"{}")
            producer = root / "producer"
            producer.write_bytes(b"producer")
            projection = {"schema": "airk.native.cuda-package-projection/1", "activation": False,
                          "qualification": False, "target": package.TARGET, "static_core_build": core,
                          "descriptor": {"name": "airk-cuda-runtime.json", "sha256": sha(b"{}")}, "files": rows}
            projection_path = root / "projection.json"
            projection_path.write_bytes(json.dumps(projection).encode())
            execution = {"schema": "airk.native.linux-cuda-product-execution/1", "runtime_root": str(runtime),
                         "projection": {"path": str(projection_path), "sha256": sha(projection_path.read_bytes())},
                         "descriptor": projection["descriptor"], "files": {r["name"]: r["sha256"] for r in rows},
                         "request": {"path": str(request), "sha256": sha(b"{}")},
                         "producer": {"path": str(producer), "sha256": sha(b"producer")},
                         "static_core": {"path": str(root / "static-core.json"), "sha256": core}}
            execution_path = root / "execution.json"
            execution_path.write_bytes(json.dumps(execution).encode())
            handoff = {"static_ort": {"build_receipt_sha256": core}}
            pins = (str(execution_path), sha(execution_path.read_bytes()))
            with self.assertRaisesRegex(ValueError, "machine prerequisites"):
                package.require_native_activation_projection(
                    str(projection_path), execution["projection"]["sha256"], handoff,
                    native_execution_receipt=pins, repo_root=None)
            # Without the NVIDIA row the same custody is accepted.
            (runtime / "libcudart.so.12").unlink()
            projection["files"] = [r for r in rows if r["name"] != "libcudart.so.12"]
            projection_path.write_bytes(json.dumps(projection).encode())
            execution["projection"]["sha256"] = sha(projection_path.read_bytes())
            execution["files"].pop("libcudart.so.12")
            execution_path.write_bytes(json.dumps(execution).encode())
            projection["files"].append({"name": "airk-linux-cuda-build-provenance.json", "bytes": 1, "sha256": sha(b"p")})
            (runtime / "airk-linux-cuda-build-provenance.json").write_bytes(b"p")
            projection_path.write_bytes(json.dumps(projection).encode())
            execution["projection"]["sha256"] = sha(projection_path.read_bytes())
            execution["files"]["airk-linux-cuda-build-provenance.json"] = sha(b"p")
            execution_path.write_bytes(json.dumps(execution).encode())
            result = package.require_native_activation_projection(
                str(projection_path), execution["projection"]["sha256"], handoff,
                native_execution_receipt=(str(execution_path), sha(execution_path.read_bytes())), repo_root=None)
            self.assertEqual(set(result["files"]), set(names) - {"libcudart.so.12"} | {"airk-linux-cuda-build-provenance.json"})