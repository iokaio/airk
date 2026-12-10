# SPDX-License-Identifier: Apache-2.0
"""Verify exact publisher notices and catalogs staged with embedded models."""
import hashlib
from pathlib import Path
import runpy
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
LEGAL = runpy.run_path(str(ROOT / "scripts/license-notices.py"))
SOURCES = {
    "all-MiniLM-L6-v2/LICENSE": "third_party/models/minilm-LICENSE.txt",
    "all-MiniLM-L6-v2/provenance.json": "crates/airk-retrieval/src/model_catalog.json",
    "gte-reranker-modernbert-base/LICENSE-Apache-2.0.txt": "scripts/workbench-scoring/LICENSE-Apache-2.0.txt",
    "gte-reranker-modernbert-base/NOTICE.md": "scripts/workbench-scoring/NOTICE.md",
    "gte-reranker-modernbert-base/provenance.json": "scripts/workbench-scoring/gte-catalog.json",
}


class AuthenticatedLegalPayloads(unittest.TestCase):
    def test_exact_publisher_text_and_provenance_survive_staging(self):
        with tempfile.TemporaryDirectory() as temporary:
            stage = Path(temporary)
            LEGAL["stage_model_notices"](ROOT, stage)
            self.assertEqual({p.relative_to(stage).as_posix() for p in stage.rglob("*") if p.is_file()}, set(SOURCES))
            for relative, original in SOURCES.items():
                self.assertEqual((stage / relative).read_bytes(), (ROOT / original).read_bytes())
            self.assertEqual(hashlib.sha256((stage / "all-MiniLM-L6-v2/LICENSE").read_bytes()).hexdigest(),
                             "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30")
            self.assertEqual(hashlib.sha256((stage / "gte-reranker-modernbert-base/LICENSE-Apache-2.0.txt").read_bytes()).hexdigest(),
                             "c71d239df91726fc519c6eb72d318ec65820627232b2f796219e87dcf35d0ab4")

    def test_workspace_license_is_bound_to_package_version_source_and_text(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = "registry+fixture"
            resolved = {("candle-core", "0.11.1", source): root / "Cargo.toml"}
            text = root / "LICENSE"
            text.write_bytes((ROOT / "scripts/workbench-scoring/LICENSE-Apache-2.0.txt").read_bytes())
            for name in ("candle-nn", "candle-transformers"):
                package = {"name": name, "version": "0.11.1", "source": source}
                self.assertEqual(LEGAL["shared_workspace_license"](package, resolved), text)
                with self.assertRaisesRegex(ValueError, "Missing pinned"):
                    LEGAL["shared_workspace_license"]({**package, "source": "another registry"}, resolved)
                self.assertIsNone(LEGAL["shared_workspace_license"]({**package, "version": "0.11.2"}, resolved))
            text.write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "license digest differs"):
                LEGAL["shared_workspace_license"](package, resolved)
