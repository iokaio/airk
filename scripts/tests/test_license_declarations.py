# SPDX-License-Identifier: Apache-2.0
"""Pinned declaration provenance must remain distinct from recovered license text."""
import hashlib
import importlib.util
from pathlib import Path
import tempfile
import shutil
import tomllib
import unittest

SCRIPT = Path(__file__).resolve().parents[1] / "license-notices.py"
SPEC = importlib.util.spec_from_file_location("license_notices", SCRIPT)
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)


class DeclarationTests(unittest.TestCase):
    def test_trained_model_notices_retain_all_four_companions_and_exact_catalog(self):
        root = Path(__file__).resolve().parents[2]
        expected = {'minilm-LICENSE.txt':'LICENSE'}
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary)/'notices'
            MODULE.stage_model_notices(root, output)
            staged = output/'all-MiniLM-L6-v2'
            self.assertEqual({p.name for p in staged.iterdir()}, {*expected.values(),'provenance.json'})
            for source, destination in expected.items():
                self.assertEqual((staged/destination).read_bytes(),(root/'third_party/models'/source).read_bytes())
            self.assertEqual((staged/'provenance.json').read_bytes(),
                             (root/'crates/airk-retrieval/src/model_catalog.json').read_bytes())
            self.assertEqual(hashlib.sha256((staged/'LICENSE').read_bytes()).hexdigest(), 'cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30')

    def test_any_mutated_companion_refuses_before_model_notice_output(self):
        root = Path(__file__).resolve().parents[2]
        for changed in ['minilm-LICENSE.txt']:
            with self.subTest(changed=changed), tempfile.TemporaryDirectory() as temporary:
                fixture = Path(temporary)/'source'
                models = fixture/'third_party/models'
                models.mkdir(parents=True)
                catalog = fixture/'crates/airk-retrieval/src/model_catalog.json'
                catalog.parent.mkdir(parents=True)
                shutil.copyfile(root/'crates/airk-retrieval/src/model_catalog.json',catalog)
                scorer_catalog = Path("scripts/workbench-scoring/gte-catalog.json")
                (fixture / scorer_catalog.parent).mkdir(parents=True)
                shutil.copyfile(root / scorer_catalog, fixture / scorer_catalog)
                for name in MODULE.MODEL_COMPANIONS:
                    shutil.copyfile(root/'third_party/models'/name, models/name)
                with (models/changed).open('ab') as output:output.write(b'changed')
                destination = Path(temporary)/'output'
                with self.assertRaisesRegex(ValueError,'digest mismatch'):
                    MODULE.stage_model_notices(fixture,destination)
                self.assertFalse(destination.exists())

    def test_diskann_uses_actual_text_at_its_locked_source_revision(self):
        import json

        root = Path(__file__).resolve().parents[2]
        records = json.loads((root / "third_party/licenses/sources.json").read_text(encoding="utf-8"))
        packages = tomllib.loads((root / "Cargo.lock").read_text(encoding="utf-8"))["package"]
        identity = ("diskann", "0.59.0")
        record, = [row for row in records if (row["name"], row["version"]) == identity]
        locked, = [row for row in packages if (row["name"], row["version"]) == identity]
        self.assertEqual(locked["source"], "registry+https://github.com/rust-lang/crates.io-index")
        self.assertEqual(locked["checksum"], "e04719f08c5cdc954cba48e92db4103f1f7f695de6b28fb33f4c0c78e07565e4")

        revision = "c84530e57c0305a2502c35770301ce5667f265f7"
        digest = "7c77a44a8acd9b41fdc209864a8016b3d430b5d0e09309818d5b7444336df744"
        self.assertEqual(record["revision"], revision)
        self.assertEqual(record["repository"], "https://github.com/microsoft/DiskANN")
        self.assertFalse(record["missing_text"])
        self.assertNotIn("release_disposition", record)
        self.assertEqual(record["files"], [{
            "file": "LICENSE.txt",
            "url": f"https://raw.githubusercontent.com/microsoft/DiskANN/{revision}/LICENSE.txt",
            "sha256": digest,
        }])
        license_text = (root / "third_party/licenses/diskann-0.59.0/LICENSE.txt").read_bytes()
        self.assertEqual(hashlib.sha256(license_text).hexdigest(), digest)
        self.assertIn(b"Copyright (c) Microsoft Corporation.", license_text)

    def test_original_manifest_is_authenticated_and_tampering_is_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory)
            original = b'[package]\nname="fictional"\nlicense="MIT"\n'
            (source / "Cargo.toml.orig").write_bytes(original)
            (source / "Cargo.toml").write_text("normalized Cargo manifest", encoding="utf-8")
            record = {"name": "fictional", "revision": "a" * 40,
                      "declaration": {"sha256": hashlib.sha256(original).hexdigest()},
                      "standalone_text_review": {"result": "unresolved"}, "missing_text": True}
            result = MODULE.declaration_provenance(source, record)
            self.assertEqual(result["standalone_text_review"]["result"], "unresolved")
            self.assertNotIn("license_files", result)
            (source / "Cargo.toml.orig").write_bytes(original + b"changed")
            with self.assertRaisesRegex(ValueError, "digest mismatch"):
                MODULE.declaration_provenance(source, record)

    def test_old_archive_uses_its_unnormalized_manifest(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory)
            original = b"original manifest"
            (source / "Cargo.toml").write_bytes(original)
            record = {"name": "fictional", "revision": "b" * 40,
                      "declaration": {"sha256": hashlib.sha256(original).hexdigest()}}
            self.assertEqual(MODULE.declaration_provenance(source, record)["revision"], "b" * 40)
            self.assertEqual(MODULE.declaration_provenance(source, None), {})



class ReleaseDispositionTests(unittest.TestCase):
    def test_disposition_applies_only_to_its_exact_version_and_revision(self):
        record = {"name": "fictional", "version": "1.0.0", "revision": "a" * 40,
                  "release_disposition": {"date": "2026-10-30", "decision": "accepted-publisher-declaration",
                                          "version": "1.0.0", "revision": "a" * 40, "evidence": "fixture",
                                          "decided_by": "maintainer"}}
        self.assertIsNotNone(MODULE.release_disposition(record, "1.0.0"))
        self.assertIsNone(MODULE.release_disposition(record, "1.0.1"), "a changed version needs re-review")
        self.assertIsNone(MODULE.release_disposition(dict(record, revision="b" * 40), "1.0.0"))
        self.assertIsNone(MODULE.release_disposition({"name": "fictional", "version": "1.0.0"}, "1.0.0"))

    def test_checked_in_unresolved_cases_have_complete_dispositions(self):
        import json
        sources = json.loads((Path(__file__).resolve().parents[2] / "third_party" / "licenses" / "sources.json").read_text(encoding="utf-8"))
        lock = (Path(__file__).resolve().parents[2] / "Cargo.lock").read_text(encoding="utf-8")
        # Historical records (for example htmlescape) left the graph and need no current disposition.
        current = [item for item in sources if item.get("missing_text")
                   and f'name = "{item["name"]}"\nversion = "{item["version"]}"' in lock]
        self.assertEqual(len(current), 3)
        for record in current:
            self.assertIsNotNone(MODULE.release_disposition(record, record["version"]), record["name"])

if __name__ == "__main__":
    unittest.main()
