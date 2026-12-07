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

    def build_product(self, root, extra=None, provider_bytes=None, notice_bytes=b"original notice text\n"):
        """A minimal product: descriptor and provenance in the Rust-emitted shapes,
        two provider ELFs, one notice, and optional extra projected files."""
        sha = lambda data: hashlib.sha256(data).hexdigest()
        runtime = root / "runtime"
        runtime.mkdir()
        shared, cuda = b"\x7fELF shared provider", b"\x7fELF cuda provider"
        notice_name = "airk-linux-cuda-notice-onnxruntime-0123456789abcdef-license.txt"
        provenance = json.dumps({"legal": [{"component": "onnxruntime", "source_sha256": "a" * 64,
            "asset": {"name": notice_name, "role": "notice", "bytes": len(notice_bytes), "sha256": sha(notice_bytes)}}]}).encode()
        vendor = b"\x7fELF NVIDIA vendor library"
        descriptor = json.dumps({"schema": "airk.native.linux-cuda-runtime-manifest/2", "closure": {
            "files": [
                {"name": "libonnxruntime_providers_shared.so", "bytes": len(shared), "sha256": sha(shared)},
                {"name": "libonnxruntime_providers_cuda.so", "bytes": len(cuda), "sha256": sha(cuda)},
                {"name": "libcudart.so.12", "bytes": len(vendor), "sha256": sha(vendor)}],
            "provenance": {"name": "airk-linux-cuda-build-provenance.json", "role": "notice",
                           "bytes": len(provenance), "sha256": sha(provenance)}}}).encode()
        names = {"airk-cuda-runtime.json": descriptor, "airk-linux-cuda-build-provenance.json": provenance,
                 "libonnxruntime_providers_shared.so": shared,
                 "libonnxruntime_providers_cuda.so": provider_bytes or cuda, notice_name: notice_bytes}
        names.update(extra or {})
        rows = []
        for name, data in names.items():
            (runtime / name).write_bytes(data)
            rows.append({"name": name, "bytes": len(data), "sha256": sha(data)})
        core = "2" * 64
        request, producer = root / "request.json", root / "producer"
        request.write_bytes(b"{}")
        producer.write_bytes(b"producer")
        projection = {"schema": "airk.native.cuda-package-projection/1", "activation": False,
                      "qualification": False, "target": package.TARGET, "static_core_build": core,
                      "descriptor": {"name": "airk-cuda-runtime.json", "sha256": sha(descriptor)}, "files": rows}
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
        return lambda: package.require_native_activation_projection(
            str(projection_path), execution["projection"]["sha256"], {"static_ort": {"build_receipt_sha256": core}},
            native_execution_receipt=(str(execution_path), sha(execution_path.read_bytes())), repo_root=None)

    def test_exact_roster_of_providers_descriptor_provenance_and_notices_is_accepted(self):
        with tempfile.TemporaryDirectory() as raw:
            result = self.build_product(Path(raw).resolve())()
            self.assertEqual(set(result["files"]), {
                "airk-cuda-runtime.json", "airk-linux-cuda-build-provenance.json",
                "libonnxruntime_providers_shared.so", "libonnxruntime_providers_cuda.so",
                "airk-linux-cuda-notice-onnxruntime-0123456789abcdef-license.txt"})

    def test_projection_refuses_a_vendor_elf_under_any_name(self):
        # Decision 76: CUDA and cuDNN are machine prerequisites. Renaming a vendor
        # ELF, or adding it under its own name, never gets it into a package.
        vendor = b"\x7fELF NVIDIA vendor library"
        for name in ("libcudart.so.12", "libairk-helper.so", "airk-scoring-data.bin"):
            with self.subTest(name=name), tempfile.TemporaryDirectory() as raw:
                verify = self.build_product(Path(raw).resolve(), extra={name: vendor})
                with self.assertRaisesRegex(ValueError, "roster differs"):
                    verify()

    def test_provider_must_match_the_descriptor_identity(self):
        with tempfile.TemporaryDirectory() as raw:
            verify = self.build_product(Path(raw).resolve(), provider_bytes=b"\x7fELF NVIDIA vendor library")
            with self.assertRaisesRegex(ValueError, "roster differs"):
                verify()

    def test_a_vendor_elf_listed_as_a_notice_is_refused(self):
        with tempfile.TemporaryDirectory() as raw:
            verify = self.build_product(Path(raw).resolve(), notice_bytes=b"\x7fELF NVIDIA vendor library")
            with self.assertRaisesRegex(ValueError, "unexpected ELF image"):
                verify()