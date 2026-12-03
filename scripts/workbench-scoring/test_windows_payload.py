# SPDX-License-Identifier: Apache-2.0
"""Guard the two Windows scoring providers and the reviewed transfer pins."""

import json
import os
from pathlib import Path
import unittest
from unittest.mock import patch

import provision_windows
import windows_payload


class WindowsPayloadTests(unittest.TestCase):
    def test_dual_configuration_enables_both_providers_in_one_native_graph(self):
        class StaticOwner:
            @staticmethod
            def configure_argv(destination, target, toolchain):
                return ["cmake", "-S", "", "-Donnxruntime_USE_CUDA=OFF", "-DCMAKE_MSVC_DEBUG_INFORMATION_FORMAT="]

        args = provision_windows.cmake_command(
            StaticOwner(), Path("output"), {}, Path("source"), "dual", Path("cuda"),
            Path("cudnn"), Path("frontend"))
        for expected in ("-Donnxruntime_USE_CUDA=ON", "-Donnxruntime_USE_WEBGPU=ON",
                         "-Donnxruntime_ENABLE_DAWN_BACKEND_D3D12=ON",
                         "-Donnxruntime_ENABLE_DAWN_BACKEND_VULKAN=OFF"):
            self.assertIn(expected, args)
        self.assertNotIn("-Donnxruntime_USE_CUDA=OFF", args)
        self.assertNotIn("-DCMAKE_MSVC_DEBUG_INFORMATION_FORMAT=", args)

    def test_manifest_refuses_to_drop_either_native_provider_or_notice(self):
        row = {"schema": "airk.workbench.windows-runtime/1", "sealed_sha256": "a" * 64,
               "provider_build_sha256": "b" * 64, "catalog_sha256": "c" * 64,
               "files": {name: {"sha256": "d" * 64, "bytes": 10}
                         for name in windows_payload.NATIVE_BUNDLE + windows_payload.NOTICES}}
        self.assertEqual(windows_payload.manifest(json.dumps(row)), row)
        for name in ("onnxruntime_providers_cuda.dll", "dxil.dll", "notices/workbench-scoring/dawn.txt"):
            with self.subTest(name=name):
                invalid = {**row, "files": {key: pin for key, pin in row["files"].items() if key != name}}
                with self.assertRaisesRegex(ValueError, "roster"):
                    windows_payload.manifest(json.dumps(invalid))

    def test_transfer_context_rejects_same_workflow_from_other_refs_or_events(self):
        env = {
            "GITHUB_ACTIONS": "true", "GITHUB_REPOSITORY": "iokaio/airk",
            "GITHUB_REPOSITORY_ID": "1418150478", "GITHUB_REPOSITORY_OWNER_ID": "152147161",
            "GITHUB_EVENT_NAME": "workflow_dispatch", "GITHUB_REF": "refs/heads/staging",
            "GITHUB_WORKFLOW_REF": "iokaio/airk/.github/workflows/github-release.yml@refs/heads/staging",
            "RUNNER_ENVIRONMENT": "github-hosted", "GITHUB_SHA": "f" * 40,
            "GITHUB_WORKFLOW_SHA": "f" * 40, "GITHUB_RUN_ID": "1", "GITHUB_RUN_ATTEMPT": "2",
        }
        with patch.dict(os.environ, env, clear=True):
            windows_payload.staging_context("github-hosted")
        for key, wrong in (("GITHUB_REF", "refs/heads/main"), ("GITHUB_EVENT_NAME", "pull_request"),
                           ("GITHUB_WORKFLOW_SHA", "a" * 40), ("RUNNER_ENVIRONMENT", "self-hosted")):
            with self.subTest(key=key), patch.dict(os.environ, {**env, key: wrong}, clear=True):
                with self.assertRaisesRegex(ValueError, "staging workflow"):
                    windows_payload.staging_context("github-hosted")


if __name__ == "__main__":
    unittest.main()
