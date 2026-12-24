# SPDX-License-Identifier: Apache-2.0
"""Generated-file controls for the settings guard."""

from contextlib import redirect_stderr, redirect_stdout
import io
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "user-scenarios"))
import settings_guard as guard

REPO = Path(__file__).resolve().parents[2]


class SettingsGuardTests(unittest.TestCase):
    def setUp(self):
        fixture = self.enterContext(tempfile.TemporaryDirectory(dir=REPO / "artifacts"))
        self.root = Path(fixture).resolve()
        self.path = self.root / "agent.toml"
        self.path.write_bytes(b"private-start\r\n")
        self.other = self.root / "copilot.json"
        self.enterContext(patch.object(guard, "EVIDENCE", self.root / "evidence"))
        self.enterContext(patch.object(guard, "check_output"))
        self.enterContext(patch.object(guard, "verify_identity"))

    def call(self, action, *tail, code=0):
        output = io.StringIO()
        with redirect_stdout(output), redirect_stderr(output):
            actual = guard.main([action, "--root", str(self.root), "--run", "run1", *tail])
        self.assertEqual(actual, code, output.getvalue())
        self.assertNotIn("private-start", output.getvalue())
        self.assertNotIn("private-after", output.getvalue())
        self.assertNotIn(str(self.root), output.getvalue())
        return output.getvalue()

    def record(self):
        self.call("record", "--file", self.path.name, "--file", self.other.name)

    def test_rewritten_and_created_files_restore_exact_bytes_and_absence(self):
        self.record()
        replacement = self.root / "rewrite"
        replacement.write_bytes(b"private-after")
        os.replace(replacement, self.path)
        self.other.write_bytes(b"new")
        self.call("compare", "--observation", "after", code=1)
        self.call("restore", "--observation", "after")
        self.assertEqual(self.path.read_bytes(), b"private-start\r\n")
        self.assertFalse(self.other.exists())
        self.call("compare", "--observation", "restored")

    def test_deleted_original_returns(self):
        self.record()
        self.path.unlink()
        self.call("compare", "--observation", "after", code=1)
        self.call("restore", "--observation", "after")
        self.assertEqual(self.path.read_bytes(), b"private-start\r\n")

    def test_refuses_a_second_rewrite_after_compare(self):
        self.record()
        self.path.write_bytes(b"private-after")
        self.other.write_bytes(b"created")
        self.call("compare", "--observation", "after", code=1)
        self.path.write_bytes(b"changed again")
        self.call("restore", "--observation", "after", code=2)
        self.assertEqual(self.other.read_bytes(), b"created")
        self.assertEqual(self.path.read_bytes(), b"changed again")

    def test_refuses_hard_link(self):
        os.link(self.path, self.other)
        self.call("record", "--file", self.path.name, code=2)

    def test_refuses_relative_escape_and_duplicate(self):
        self.call("record", "--file", "../agent.toml", code=2)
        self.call("record", "--file", self.path.name, "--file", self.path.name, code=2)

    def test_refuses_overwriting_evidence(self):
        self.record()
        self.call("record", "--file", self.path.name, code=2)
        self.call("compare", "--observation", "copy")
        self.call("compare", "--observation", "copy", code=2)

    def test_refuses_locked_file_until_holder_exits(self):
        self.record()
        self.path.write_bytes(b"private-after")
        self.call("compare", "--observation", "after", code=1)
        code = """
import os, sys
from pathlib import Path
sys.path.insert(0, sys.argv[1])
from settings_guard import open_exclusive
with os.fdopen(open_exclusive(Path(sys.argv[2]), True), 'r+b') as handle:
    if os.name != 'nt':
        import fcntl
        fcntl.flock(handle, fcntl.LOCK_EX)
    print('ready', flush=True)
    sys.stdin.readline()
"""
        with subprocess.Popen([sys.executable, "-B", "-c", code, str(Path(guard.__file__).parent), str(self.path)],
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as child:
            ready = threading.Event()
            lines = []

            def read_ready():
                lines.append(child.stdout.readline())
                ready.set()

            reader = threading.Thread(target=read_ready, daemon=True)
            reader.start()
            try:
                self.assertTrue(ready.wait(10), "Lock holder did not report readiness.")
                self.assertEqual(lines, ["ready\n"])
                self.call("restore", "--observation", "after", code=2)
            finally:
                child.stdin.close()
                child.wait(timeout=10)
                reader.join(timeout=1)
        self.call("restore", "--observation", "after")


if __name__ == "__main__":
    unittest.main()
