# SPDX-License-Identifier: Apache-2.0
"""Core ML static ORT variant policy tests; no ORT build, Cargo or network."""
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
import unittest.mock

ROOT = Path(__file__).parents[2]


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


CORE = load("airk_static_ort_coreml", ROOT / "scripts/provision-static-onnx-runtime.py")
AGGREGATE = load("airk_static_aggregate_coreml", ROOT / "scripts/static-onnx-aggregate.py")
MAC = "aarch64-apple-darwin"


def tools():
    return {"cmake": {"path": "/tools/cmake"}, "ninja": {"path": "/tools/ninja"},
            "patch": {"path": "/usr/bin/patch"}, "python": {"path": "/tools/python3"},
            "compiler": {"path": "/usr/bin/cc"}, "cxx": {"path": "/usr/bin/c++"},
            "macos_deployment_target": "13.3", "macos_sdk": "/tools/MacOSX.sdk"}


class CoreMlLockTests(unittest.TestCase):
    def test_lock_pins_the_two_upstream_core_ml_archives(self):
        lock = json.loads((ROOT / "scripts/static-onnx-coreml-lock.json").read_text(encoding="utf-8"))
        rows = {row["name"]: row for row in lock["dependencies"]}
        # Values copied from the 5 December Neo ledger entry and ORT deps.txt.
        self.assertEqual(rows["coremltools"]["sha256"],
                         "a9a95d3b3d1cbf9b9e00c145bcae4050f89042dc5b777635421dcdaf85010890")
        self.assertEqual(rows["coremltools"]["bytes"], 20043908)
        self.assertEqual(rows["psimd"]["sha256"],
                         "dc615342bcbe51ca885323e51b68b90ed9bb9fa7df0f4419dbfa0297d5e837b7")
        self.assertEqual(rows["psimd"]["bytes"], 8327)
        self.assertEqual(CORE.coreml_lock()["target"], MAC)

    def test_cpu_owner_and_dependencies_are_unchanged(self):
        self.assertNotIn("provider", CORE.owner_value(MAC))
        self.assertEqual(CORE.selected_dependencies(MAC),
                         CORE.LOCK["dependencies"] + CORE.LOCK["mac_host_dependencies"])

    def test_core_ml_is_refused_outside_apple_silicon(self):
        for target in ("x86_64-apple-darwin", "x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu"):
            with self.assertRaises(ValueError):
                CORE.owner_value(target, "coreml")
            with self.assertRaises(ValueError):
                CORE.selected_dependencies(target, provider="coreml")
        with self.assertRaises(ValueError):
            CORE.owner_value(MAC, "webgpu")

    def test_core_ml_owner_records_the_provider_and_its_lock(self):
        owner = CORE.owner_value(MAC, "coreml")
        self.assertEqual(owner["provider"], "coreml")
        self.assertEqual(len(owner["provider_lock_sha256"]), 64)
        names = [row["name"] for row in CORE.selected_dependencies(MAC, provider="coreml")]
        self.assertEqual(names[-2:], ["coremltools", "psimd"])


class CoreMlDestinationTests(unittest.TestCase):
    def test_destination_provider_drives_configure_and_cannot_be_swapped(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            cpu = CORE.owned_destination(root / "cpu", MAC, create=True)
            coreml = CORE.owned_destination(root / "coreml", MAC, create=True, provider="coreml")
            self.assertEqual(CORE.provider_of(cpu), "cpu")
            self.assertEqual(CORE.provider_of(coreml), "coreml")
            plain = CORE.configure_argv(cpu, MAC, tools())
            self.assertIn("-Donnxruntime_USE_COREML=OFF", plain)
            self.assertFalse(any("unguarded-availability" in flag for flag in plain))
            accelerated = CORE.configure_argv(coreml, MAC, tools())
            self.assertIn("-Donnxruntime_USE_COREML=ON", accelerated)
            self.assertNotIn("-Donnxruntime_USE_COREML=OFF", accelerated)
            self.assertIn("-DCMAKE_CXX_FLAGS=-Wno-error=unguarded-availability-new", accelerated)
            self.assertIn("-DCMAKE_OSX_DEPLOYMENT_TARGET=13.3", accelerated)
            with self.assertRaises(ValueError):
                CORE.owned_destination(coreml, MAC, provider="cpu")
            with self.assertRaises(ValueError):
                CORE.owned_destination(cpu, MAC, provider="coreml")


def ninja():
    rules = ["build libonnxruntime_%s.a: CXX_STATIC_LIBRARY_LINKER__%s_Release %s.o" % (name, name, name)
             for name in CORE.STATIC_COMPONENTS]
    rules += ["build _deps/re2-build/libre2.a: CXX_STATIC_LIBRARY_LINKER__re2_Release re2.o",
              "build _deps/pytorch_cpuinfo-build/libcpuinfo.a: C_STATIC_LIBRARY_LINKER__cpuinfo_Release cpuinfo.o",
              "build libcoreml_proto.a: CXX_STATIC_LIBRARY_LINKER__coreml_proto_Release proto.o",
              "build libonnxruntime_providers_coreml.a: CXX_STATIC_LIBRARY_LINKER__onnxruntime_providers_coreml_Release"
              " coreml.o || libcoreml_proto.a libonnxruntime_common.a"]
    return "\n".join(rules) + "\n"


class CoreMlAggregateTests(unittest.TestCase):
    def closure(self, providers):
        return AGGREGATE.runtime_closure(ninja(), CORE.STATIC_COMPONENTS, False, CORE.relative_name, providers)

    def test_cpu_closure_excludes_the_core_ml_archives(self):
        names = self.closure(())
        self.assertEqual(len(names), 12)
        self.assertNotIn("libonnxruntime_providers_coreml.a", names)
        self.assertNotIn("libcoreml_proto.a", names)

    def test_core_ml_root_pulls_its_proto_archive(self):
        names = self.closure(("coreml",))
        self.assertEqual(len(names), 14)
        self.assertIn("libonnxruntime_providers_coreml.a", names)
        self.assertIn("libcoreml_proto.a", names)

    def test_a_missing_provider_archive_refuses(self):
        text = "\n".join(line for line in ninja().splitlines() if "providers_coreml" not in line)
        with self.assertRaises(ValueError):
            AGGREGATE.runtime_closure(text, CORE.STATIC_COMPONENTS, False, CORE.relative_name, ("coreml",))


if __name__ == "__main__":
    unittest.main()
