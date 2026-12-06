# SPDX-License-Identifier: Apache-2.0
"""Windows fixture controls for the copied Workbench locator witness."""

import sys
import unittest
from types import SimpleNamespace
from unittest.mock import patch


@unittest.skipUnless(sys.platform == "win32", "requires the Windows console harness")
class ProcessWitnessTests(unittest.TestCase):
    def test_copies_from_private_owner_child_and_rejects_the_console_pid(self):
        from agent_turn_console import ProcessWitness, normalized

        image = r"C:\fixture\airk.exe"
        pipe = r"\\.\pipe\airk-1.4-wb-child-" + "a" * 32
        owner = SimpleNamespace(pid=20, ppid=lambda: 10, exe=lambda: image,
                                cmdline=lambda: [image, "workbench", "owner-stdio"])
        console = SimpleNamespace(pid=10, ppid=lambda: 1, exe=lambda: image,
                                  cmdline=lambda: [image, "workbench", "--console"])
        bridge = SimpleNamespace(pid=40, create_time=lambda: 5.0,
                                 cmdline=lambda: [image, "workbench", "evidence-mcp"],
                                 parents=lambda: [owner, console])
        witness = ProcessWitness.__new__(ProcessWitness)
        witness.client = console.pid
        witness.bridge = normalized(image)
        witness.bridge_pipes = {}

        with patch("agent_turn_console.psutil.Process", return_value=bridge):
            for pid, expected in [(10, {}), (21, {}), (20, {pipe: f"20:123:{pipe}"})]:
                with self.subTest(owner_pid=pid):
                    locator = f"{pid}:123:{pipe}"
                    bridge.environ = lambda: {"AIRK_WORKBENCH_EVIDENCE_PIPE": locator}
                    witness.observe_bridge({"pid": 40, "created": 5.0})
                    self.assertEqual(witness.bridge_pipes, expected)
