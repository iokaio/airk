# SPDX-License-Identifier: Apache-2.0
"""Windows fixture controls for console paging and the Workbench locator witness."""

import sys
import unittest
from types import SimpleNamespace
from unittest.mock import patch


@unittest.skipUnless(sys.platform == "win32", "requires the Windows console harness")
class ConsoleComposerTests(unittest.TestCase):
    def test_paced_typing_waits_for_plain_picker_and_rich_composer_echoes(self):
        from agent_turn_console import type_and_observe

        child = SimpleNamespace(poll=lambda: None)
        for echo in ("> 3", "  ▌ > 3"):
            with self.subTest(echo=echo), patch("console.key") as press, patch(
                "console.cells", side_effect=["│ > 3 Fictional Project │\n>\nEnter", f"{echo}\nEnter"],
            ) as read, patch("console.time.sleep"):
                type_and_observe(child, 120, "3")
                press.assert_called_once_with(0, "3")
                self.assertEqual(read.call_count, 2)

    def test_paste_witness_writes_the_line_break_and_text_in_one_burst(self):
        import agent_turn_console  # Registers the shared UI review helper path.
        from console import paste_input

        with patch("console.write_input") as write:
            paste_input("\rx")
        write.assert_called_once()
        self.assertEqual(
            [(record.Char, record.KeyDown) for record in write.call_args.args[0]],
            [("\r", True), ("\r", False), ("x", True), ("x", False)],
        )


@unittest.skipUnless(sys.platform == "win32", "requires the Windows console harness")
class ProcessWitnessTests(unittest.TestCase):
    def test_counts_direct_selected_identity_and_tracks_its_descendants(self):
        from agent_turn_console import ProcessWitness, normalized

        airk = r"C:\fixture\airk.exe"
        adapter = r"C:\fixture\copilot.exe"
        rows = [
            {"pid": 44, "parent": 33, "created": 5, "image": adapter},
            {"pid": 55, "parent": 44, "created": 6, "image": r"C:\fixture\pwsh.exe"},
            {"pid": 66, "parent": 20, "created": 4, "image": r"C:\other\copilot.exe"},
            {"pid": 22, "parent": 11, "created": 2, "image": airk},
            {"pid": 77, "parent": 22, "created": 3, "image": adapter},
            {"pid": 33, "parent": 20, "created": 3, "image": adapter},
            {"pid": 20, "parent": 11, "created": 2, "image": airk, "owner_stdio": True},
        ]
        witness = ProcessWitness.__new__(ProcessWitness)
        witness.client = 11
        witness.expected = normalized(adapter)
        witness.before = []
        witness.seen = {(row["pid"], row["created"]): row for row in rows}
        witness.bridge_pipes = {}
        witness.alive = lambda row: row["pid"] in {44, 55, 66, 77}
        evidence = witness.evidence([])
        self.assertEqual([row["pid"] for row in evidence["turn_roots"]], [33])
        self.assertEqual([row["pid"] for row in evidence["survivors"]], [44, 55])

        second = {"pid": 88, "parent": 20, "created": 5, "image": adapter}
        witness.seen[(88, 5)] = second
        self.assertEqual([row["pid"] for row in witness.evidence([])["turn_roots"]], [33, 88])

    def test_stop_uses_the_native_hotkey_only_while_active(self):
        import win32con
        from agent_turn_console import stop_active
        console = SimpleNamespace(lane="fixture", stop_sent=False, wait=lambda *a, **k: None)
        active = {"phase": "streaming", "stop_status": "running"}
        with patch("agent_turn_console.read_events", return_value=[]), patch("agent_turn_console.latest_turn", return_value=active), patch("agent_turn_console.key") as key:
            self.assertTrue(stop_active(console, {}, 0))
            key.assert_called_once_with(win32con.VK_F8)
        console.stop_sent = False
        with patch("agent_turn_console.read_events", return_value=[]), patch("agent_turn_console.latest_turn", return_value={"phase": "terminal", "stop_status": "stopped"}), patch("agent_turn_console.key") as key:
            self.assertFalse(stop_active(console, {}, 0))
            key.assert_not_called()

    def test_pages_through_the_trail_and_captures_markers_in_the_active_frame(self):
        from agent_turn_console import observe_trail_pages

        first = "Rows 1–27 of 61 · PgUp/PgDn\n{"
        middle = 'Rows 28–54 of 61 · PgUp/PgDn\n"path": "payout_export.py"'
        last = 'Rows 55–61 of 61 · PgUp/PgDn\n"kind": "agent_statement"\n"kind": "command_exit"'
        frames = iter((middle, last))
        captures = []

        def wait(predicate):
            active = next(frames)
            self.assertTrue(predicate([], active))
            return [], active

        console = SimpleNamespace(wait=wait, capture=lambda name, frame: captures.append((name, frame)))
        with patch("agent_turn_console.key") as page_down:
            self.assertEqual(observe_trail_pages(console, first), [first, middle, last])
        self.assertEqual(page_down.call_count, 2)
        self.assertEqual(captures, [("trail-payout-citation", middle), ("trail-agent-statement", last),
                                    ("trail-command-exit", last)])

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
