# SPDX-License-Identifier: Apache-2.0
"""Local source build handoff and copied public experiment dependency closure."""
import importlib.util
from contextlib import redirect_stdout
from datetime import datetime, timezone
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

SPEC = importlib.util.spec_from_file_location("local_build",Path(__file__).parents[1] / "local-build.py")
BUILD = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(BUILD)


class LocalBuildTests(unittest.TestCase):
    def test_main_accepts_the_current_pair_and_records_unknown_git_state(self):
        builder = BUILD.load_script("build-service-runtime")
        guide = (BUILD.ROOT/"scripts/local-build-README.md").read_text()
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            (root/"scripts").mkdir()
            (root/"scripts/local-build-README.md").write_text(guide)
            (root/"Cargo.toml").write_text('[workspace.package]\nversion="1.9.0"\n')
            child_environment = {"VERIFIED_CHILD_ONLY":"yes"}
            def build(command,**options):
                self.assertEqual(options["env"],child_environment)
                output = Path(command[command.index("--destination")+1]); output.mkdir()
                from scripts.tests.test_package_native import split_runtime
                split_runtime(output, "x86_64-pc-windows-msvc", {"sha256": "1" * 64, "files": 1}, version="1.9.0")
            fixed = datetime(2026,11,7,12,0,tzinfo=timezone.utc)
            with patch.object(BUILD,"ROOT",root), patch.object(BUILD,"load_script",return_value=builder), patch.object(BUILD,"build_environment",return_value=child_environment), patch.object(BUILD,"stage_support") as support, patch.object(BUILD,"git",return_value=None), patch.object(BUILD.platform,"system",return_value="Windows"), patch.object(BUILD.platform,"machine",return_value="AMD64"), patch.object(BUILD.subprocess,"run",side_effect=build), patch.object(BUILD,"datetime",Mock(now=Mock(return_value=fixed))), patch.object(sys,"argv",["local-build.py","--profile","debug"]), redirect_stdout(io.StringIO()):
                BUILD.main()
            output = root/"builds/20261107-120000-windows-x86_64"
            text = (output/"README.md").read_text()
            self.assertIn("runtime/airksvc.exe",text)
            self.assertIn("working-tree state unavailable",text)
            self.assertFalse((output/"runtime/airk-embed.exe").exists())
            support.assert_called_once_with(output)

    def test_source_conversion_and_cache_verification_share_one_child_environment(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            for source in (None, root):
                args = SimpleNamespace(source_directory=source)
                with self.subTest(source=source), patch.object(BUILD, "ROOT", root), patch.dict(BUILD.os.environ), patch.object(BUILD.subprocess, "run") as run:
                    BUILD.os.environ.pop("AIRK_BUNDLED_MODEL_DIR", None)
                    env = BUILD.build_environment(args)
                    cache = root / "target/local-vector-model"
                    command = [sys.executable, "-I", "-B", str(root / "scripts/provision-local-model.py"), "--destination", str(cache)]
                    if source:
                        command += ["--source-directory", str(source)]
                    self.assertEqual(run.call_args.args[0], command)
                    self.assertEqual(env["AIRK_BUNDLED_MODEL_DIR"], str(cache))
                    self.assertNotIn("AIRK_BUNDLED_MODEL_DIR", BUILD.os.environ)

    def test_public_experiment_closure_imports_without_the_original_checkout(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            recorded = BUILD.stage_support(root)
            manifest = json.loads((root/"tools/input-manifest.json").read_text())
            self.assertEqual(manifest["files"],recorded)
            for relative,row in recorded.items():
                self.assertEqual(BUILD.digest(root/relative),row["sha256"])
            # -I removes checkout/PYTHONPATH help. These execute imports/help only;
            # no AIRK, Cargo, HTTP server or runtime installation is launched.
            for relative in ("tools/check-service-clients.py","examples/local_http_client.py"):
                result = subprocess.run([sys.executable,"-I",str(root/relative),"--help"],cwd=root,capture_output=True,text=True,timeout=20)
                self.assertEqual(result.returncode,0,result.stderr)
            for relative in ("tools/check-runtime-upgrade.py","tools/http_fixture.py","tools/owned-runtime-processes.py"):
                script = "import importlib.util; s=importlib.util.spec_from_file_location('copied',"+repr(str(root/relative))+"); m=importlib.util.module_from_spec(s); s.loader.exec_module(m)"
                result = subprocess.run([sys.executable,"-I","-c",script],cwd=root,capture_output=True,text=True,timeout=20)
                self.assertEqual(result.returncode,0,result.stderr)
            clients = root / "tools/check-service-clients.py"
            program = (
                "import importlib.util; "
                "spec = importlib.util.spec_from_file_location('clients', " + repr(str(clients)) + "); "
                "module = importlib.util.module_from_spec(spec); spec.loader.exec_module(module); "
                "assert module.runtime_builder().split_receipts().PAIR_METADATA == 4"
            )
            result = subprocess.run([sys.executable, "-I", "-c", program], cwd=root,
                                    capture_output=True, text=True, timeout=20)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertTrue((root/"crates/airk-retrieval/src/model_catalog.json").is_file())
            self.assertFalse((root/"Cargo.toml").exists())

    def test_generated_guide_uses_owned_canonical_https_experiment(self):
        guide = (BUILD.ROOT/"scripts/local-build-README.md").read_text()
        self.assertIn("python tools/check-service-clients.py --runtime-dir runtime --files 1",guide)
        self.assertIn("native-reviewed Index setup",guide)
        self.assertIn("exact instance-bound managed Stop",guide)
        self.assertIn("GET /api/v1/tools",guide)
        for obsolete in ("{{EMBED}}","{{SETUP}}","serve --runtime-dir","@scope mcp","service register --runtime-dir"):
            self.assertNotIn(obsolete,guide)


if __name__ == "__main__":
    unittest.main()
