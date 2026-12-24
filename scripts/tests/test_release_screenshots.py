# SPDX-License-Identifier: Apache-2.0
"""The folder of a screenshot run against a stand-in for the installed command."""
import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

SOURCE = Path(__file__).resolve().parents[1] / "release-screenshots" / "capture.py"
SPEC = importlib.util.spec_from_file_location("release_screenshots", SOURCE)
capture = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(capture)

OWN, OTHER = "idx_" + "1" * 32, "idx_" + "2" * 32
FIXTURE = {"name": "payout-demo-1", "directory": "payout", "files": {"sample.py": "pass\n"}, "share": False}


class Installed:
    """Records each command and answers as `airk … --json` does in `data`."""

    def __init__(self, states=("unavailable", "available")):
        self.calls, self.states, self.names = [], list(states), {OTHER: "ledger"}

    def __call__(self, *words):
        self.calls.append(words)
        if "--preview" in words:
            return {"request_id": "req_" + "a" * 8}
        if words[:2] == ("folder", "add"):
            self.names[OWN] = words[words.index("--name") + 1]
            return {"receipt": {"index_id": OWN}}
        if words[:2] == ("index", "status"):
            return {"folders": [{"index_status": {"index_state": self.states.pop(0), "freshness": {"state": "current"}}}]}
        if words[:2] == ("folder", "list"):
            return {"folders": [{"index": {"id": key, "name": name, "backing": {"root": "E:\\books\\" + name}}}
                                for key, name in self.names.items()]}
        if words[:2] == ("group", "list"):
            return {"groups": [{"group": {"id": "prj_" + "3" * 32, "name": name}} for name in ("quarter end", *self.names.values())]}
        return {}


class FolderOfOneRun(unittest.TestCase):
    def test_the_folder_is_reviewed_indexed_and_leaves_nothing(self):
        airk = Installed()
        with tempfile.TemporaryDirectory() as temporary:
            folder = capture.Folder(airk, Path(temporary), FIXTURE)
            folder.add()
            folder.current(rest=lambda _: None)
            self.assertEqual(sorted(path.name for path in folder.root.iterdir()),
                             ["sample.py"])
            add = ("folder", "add", str(folder.root), "--name", "payout-demo-1", "--watch", "on")
            self.assertEqual(airk.calls, [(*add, "--preview"), (*add, "--apply", "req_aaaaaaaa"),
                                          ("index", "status", "--in", OWN), ("index", "status", "--in", OWN)])
            airk.calls.clear()
            folder.remove()
        remove, purge = ("folder", "remove", OWN), ("index", "purge", "--in", OWN)
        confirmed = ("--apply", "req_aaaaaaaa", "--confirm", "payout-demo-1")
        self.assertEqual(airk.calls, [("folder", "list"), (*remove, "--preview"), (*remove, *confirmed),
                                      (*purge, "--preview"), (*purge, *confirmed)])

    def test_a_folder_that_was_never_added_is_not_removed(self):
        airk = Installed()
        capture.Folder(airk, Path("unused"), FIXTURE).remove()
        self.assertEqual(airk.calls, [("folder", "list")])

    def test_an_index_that_never_arrives_ends_the_wait(self):
        times = iter((0, 10, capture.INDEXING_SECONDS))
        with tempfile.TemporaryDirectory() as temporary:
            folder = capture.Folder(Installed(["unavailable"] * 2), Path(temporary), FIXTURE)
            folder.add()
            with self.assertRaisesRegex(RuntimeError, "no current index within"):
                folder.current(clock=lambda: next(times), rest=lambda _: None)

    def test_other_folders_groups_and_the_profile_may_not_be_shown(self):
        airk = Installed()
        airk.names[OWN] = "payout-demo-1"
        own = capture.Folder(airk, Path("unused"), FIXTURE)
        own.id = OWN
        with patch.dict(capture.os.environ, {"USERNAME": "robin", "USERPROFILE": "C:\\Users\\robin"}):
            self.assertEqual(capture.forbidden_text(airk, [own]),
                             ["C:\\Users\\robin", "E:\\books\\ledger", "ledger", "quarter end", "robin"])


if __name__ == "__main__":
    unittest.main()
