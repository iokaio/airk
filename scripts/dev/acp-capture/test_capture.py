# SPDX-License-Identifier: Apache-2.0
import unittest
from pathlib import Path

from capture import AGENT_MODE, MODEL, exchange


class Wire:
    def __init__(self, workspace, second):
        self.sent = []
        self.frames = iter([
            self.permission(workspace / "existing.txt", "one"),
            self.permission(second, "two"),
            {"id": 3, "result": {"stopReason": "end_turn"}},
        ])

    @staticmethod
    def permission(path, request_id):
        return {"method": "session/request_permission", "id": request_id, "params": {
            "sessionId": "fixture",
            "toolCall": {"kind": "edit", "locations": [{"path": str(path)}]},
            "options": [{"kind": "reject_once", "optionId": "no"},
                        {"kind": "allow_once", "optionId": "yes"}],
        }}

    def result(self, request_id):
        if request_id == 1:
            return {"protocolVersion": 1}
        return {"sessionId": "fixture", "models": {"currentModelId": MODEL},
                "modes": {"currentModeId": AGENT_MODE},
                "configOptions": [{"id": "allow_all", "currentValue": "off"}]}

    def send(self, frame):
        self.sent.append(frame)

    def read(self):
        return next(self.frames, None)


class CaptureTest(unittest.TestCase):
    def setUp(self):
        self.workspace = Path.cwd().resolve() / "unused-fixture-path"

    def test_one_edit_rejected_and_creation_allowed(self):
        wire = Wire(self.workspace, self.workspace / "new.txt")
        answers, stop = exchange(wire, self.workspace, False)
        self.assertEqual((answers, stop), (["reject_once", "allow_once"], "end_turn"))
        self.assertEqual(wire.sent[-2:], [
            {"id": "one", "result": {"outcome": {"outcome": "selected", "optionId": "no"}}},
            {"id": "two", "result": {"outcome": {"outcome": "selected", "optionId": "yes"}}},
        ])

    def test_unexpected_target_cancelled(self):
        wire = Wire(self.workspace, self.workspace.parent / "new.txt")
        answers, _ = exchange(wire, self.workspace, False)
        self.assertEqual(answers, ["reject_once", "cancelled"])
        self.assertEqual(wire.sent[-1]["result"], {"outcome": {"outcome": "cancelled"}})


if __name__ == "__main__":
    unittest.main()
