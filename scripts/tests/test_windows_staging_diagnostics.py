# SPDX-License-Identifier: Apache-2.0
"""Exercise Windows runtime publish diagnostics with a real lock."""
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import unittest


@unittest.skipUnless(os.name == "nt", "requires Windows file sharing")
class WindowsPublishDiagnosticsTests(unittest.TestCase):
    def test_nested_file_holder_is_reported_and_release_allows_publication(self):
        scripts = Path(__file__).resolve().parents[1]
        build = runpy.run_path(str(scripts / "build-service-runtime.py"))
        with tempfile.TemporaryDirectory() as temporary:
            destination = Path(temporary) / "published"
            with build["runtime_staging"](destination) as staging:
                held = staging / "notice.txt"
                working = staging / "compiler-cwd"
                working.mkdir()
                command = [sys.executable, "-I", "-B", "-c", "import sys; sys.stdin.buffer.read(1)"]
                # The child owns the inherited stdout handle as soon as Popen returns.
                with held.open("wb") as stream:
                    stream.write(b"notice")
                    stream.flush()
                    child = subprocess.Popen(command, cwd=working, stdin=subprocess.PIPE, stdout=stream)
                with child:
                    try:
                        own_file = staging / "build.json"
                        with own_file.open("wb"), self.assertRaises(PermissionError) as failure:
                            build["publish_staging_with_diagnostics"](staging, destination)
                        self.assertEqual(failure.exception.winerror, 5)
                        evidence = json.loads(failure.exception.__notes__[-1])
                        self.assertCountEqual(evidence["file_users"][str(child.pid)], ["notice.txt", "compiler-cwd"])
                        self.assertEqual(evidence["file_users"][str(os.getpid())], ["build.json"])
                        row = next(p for p in evidence["processes"] if p["ProcessId"] == child.pid)
                        self.assertEqual(row["ParentProcessId"], os.getpid())
                        self.assertIn(command[-1], row["CommandLine"])
                        self.assertFalse(evidence["destination_exists"])
                    finally:
                        child.communicate(b"x", timeout=10)
                build["publish_staging"](staging, destination)
            self.assertEqual((destination / "notice.txt").read_text(encoding="ascii"), "notice")
