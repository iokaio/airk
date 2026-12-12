# SPDX-License-Identifier: Apache-2.0
"""Exercise capture validation against the frozen predecessor bytes."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import freeze

FIXTURE = Path(__file__).resolve().parents[2] / "fixtures/vector-engine-predecessor"


class CaptureTest(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.out = self.root / "out"
        self.out.mkdir()
        source = self.root / "source"
        source.mkdir()
        (source / "sample.md").write_bytes(Path(__file__).with_name("sample.md").read_bytes())
        self.slots = {}
        for kind in ("local", "shared"):
            collection = self.root / kind / "collections-1.4" / kind
            slot = collection / "incarnations" / "fixture"
            slot.mkdir(parents=True)
            (collection / "active.json").write_text(json.dumps({"active": "fixture"}))
            (slot / "index.sqlite3").write_bytes((FIXTURE / (kind + ".sqlite")).read_bytes())
            (slot / "vectors-1.f32").write_bytes((FIXTURE / (kind + ".f32")).read_bytes())
            self.slots[kind] = slot
        objects = self.slots["local"] / "objects/models"
        objects.mkdir(parents=True)
        (objects / freeze.MANIFEST).write_bytes((FIXTURE / "local-manifest.json").read_bytes())

    def test_freeze_preserves_reviewed_bytes_and_refuses_overwrite(self):
        freeze.freeze(self.root, self.out)
        for path in self.out.iterdir():
            self.assertEqual(path.read_bytes(), (FIXTURE / path.name).read_bytes())
        with self.assertRaisesRegex(ValueError, "already contains"):
            freeze.freeze(self.root, self.out)

    def test_uncheckpointed_input_refuses_before_writing_outputs(self):
        (self.slots["shared"] / "index.sqlite3-wal").write_bytes(b"pending transaction")
        with self.assertRaisesRegex(ValueError, "checkpointed"):
            freeze.freeze(self.root, self.out)
        self.assertEqual(list(self.out.iterdir()), [])
