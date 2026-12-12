# SPDX-License-Identifier: Apache-2.0
"""Exercise Windows runtime publish diagnostics with a real lock."""
import shutil
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import unittest


@unittest.skipUnless(os.name == "nt", "requires Windows file sharing")
class WindowsPublishDiagnosticsTests(unittest.TestCase):
    def test_open_executable_remains_in_place_through_publication(self):
        scripts = Path(__file__).resolve().parents[1]
        build = runpy.run_path(str(scripts / "build-service-runtime.py"))
        with tempfile.TemporaryDirectory() as temporary:
            destination = Path(temporary) / "published"
            with build["runtime_output"](destination) as runtime:
                self.assertEqual(runtime, destination)
                image = runtime / "airksvc.exe"
                # Use an actual Windows executable and keep it running across
                # publication. Windows will refuse to delete a mapped image.
                shutil.copyfile(Path(os.environ["SystemRoot"]) / "System32/cmd.exe", image)
                with subprocess.Popen([image, "/D", "/Q"], cwd=runtime, stdin=subprocess.PIPE,
                                      stdout=subprocess.DEVNULL) as child:
                    try:
                        self.assertIsNone(child.poll())
                        self.assertFalse((runtime / "airk-install.json").exists())
                        build["publish_install_manifest"](runtime, "qualified")
                        self.assertEqual((runtime / "airk-install.json").read_text(), "qualified")
                        snapshot = runpy.run_path(str(scripts / "windows-staging-diagnostics.py"))["snapshot"]
                        evidence = snapshot(runtime, destination)
                        row = next(p for p in evidence["processes"] if p["ProcessId"] == child.pid)
                        self.assertEqual(row["ParentProcessId"], os.getpid())
                        self.assertEqual(Path(row["ExecutablePath"]), image)
                    finally:
                        child.communicate(b"exit\r\n", timeout=10)
            self.assertTrue(image.is_file())
            with self.assertRaises(FileExistsError):
                with build["runtime_output"](destination):
                    self.fail("existing published output was reused")
