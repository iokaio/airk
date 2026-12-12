# SPDX-License-Identifier: Apache-2.0
"""Preserve historical research attribution outside current native payloads."""
import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]


def load(path, name):
    spec = importlib.util.spec_from_file_location(name, ROOT / path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


FIXTURES = load("scripts/tests/test_package_native.py", "research_pair_fixtures")
PACKAGE = FIXTURES.package
EXPECTED = {
    'research/ARBITER-RESEARCH-NOTICES.md': '05fe76dee3d9bbb93b4cdfa0c632ca20e629e803b00241b3b70095267e7bb23b',
    'research/CoCLR-MIT-LICENSE.txt': '5f1ce9c03c594b38df127d923515ae50c5999076e376f01cb94d1b369c54d243',
    'research/C-UDA-1.0.md': '69aeb2c407f2ffce7f31c3aba0f1eeffac248009ec2070fcd989586ac8229c82',
    'research/CodeSearchNet-MIT-LICENSE.txt': '5ba1fd8a344040f2698ed3234aeb8f4b3e85211aa54a37048021f3eb0043be22',
    'research/ContextBench-Apache-2.0-LICENSE.txt': 'c71d239df91726fc519c6eb72d318ec65820627232b2f796219e87dcf35d0ab4',
    'research/TechQA-CDLA-Permissive-1.0.pdf': 'e12775d6b5bfdba0bb33fd691dab386f0c7573853fdc4785c40b39739f120d5f',
    'research/provenance.json': '5c6d7df67d86310cfc008b5054cd335903e9856bbb09b93d8fe7d218a8a6c12c',
    'models/minilm-v2-TRAINING-NOTICES.md': '2daba18214e777ecb68e1154c26eb9d50c9f8ef25895e4dcc8af3d9d1275e4be',
    'models/minilm-v2-LICENSE.txt': '9cc7fbd69f78ff19a188025976df20d5c17b0cec5ed79ad5d7e16d2094e46abd',
    'models/minilm-v2-provenance.json': '47d48230ca4e7160674b8329ba080b57ff1e4d15b540d597ac4919c45a7fa856',
    'models/CC-BY-4.0.txt': '9ba9550ad48438d0836ddab3da480b3b69ffa0aac7b7878b5a0039e7ab429411',
}


class ResearchNoticeContracts(unittest.TestCase):
    def test_current_native_receipt_rejects_legacy_research_files(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = {"sha256": "1" * 64, "files": 4}
            target = "x86_64-pc-windows-msvc"
            pair, build = FIXTURES.split_runtime(root, target, source, version="1.9.0")
            for name in EXPECTED:
                self.assertFalse((root / "notices" / name).exists())
            extra = root / "notices/research/provenance.json"
            extra.parent.mkdir()
            extra.write_bytes((ROOT / "third_party/research/provenance.json").read_bytes())
            FIXTURES.seal_split(root, pair, build)
            with self.assertRaisesRegex(ValueError, "outside native/legal allowlist"):
                PACKAGE.validate_runtime(root, "1.9.0", target, source)

    def test_techqa_original_dataset_terms_and_provenance_are_not_wrapper_metadata(self):
        original = (ROOT / "third_party/research/TechQA-CDLA-Permissive-1.0.pdf").read_bytes()
        self.assertTrue(original.startswith(b"%PDF-"))
        self.assertEqual(len(original),92209)
        self.assertEqual(hashlib.sha256(original).hexdigest(),"e12775d6b5bfdba0bb33fd691dab386f0c7573853fdc4785c40b39739f120d5f")
        provenance = json.loads((ROOT / "third_party/research/provenance.json").read_bytes())["original_techqa"]
        self.assertEqual(provenance["dataset_license"],"CDLA-Permissive-1.0")
        self.assertEqual(provenance["archive"]["sha256"],"6b094ef9a69718f727ce8d7e15c4d961e51032cefaa952e0d6af9d176d7ba118")
        self.assertEqual(provenance["original_readme"]["sha256"],"c5a58ed7f2780fb2c4f2e06f8933ec4afbd06b5f29f6797c7857f3812f824060")
        self.assertFalse(provenance["wrapper_metadata_is_original_license"])
        self.assertFalse(provenance["raw_data_bundled"])
        for name in ["docs/history/campaigns/arbiter/README.md","docs/history/campaigns/arbiter/ARBITER-RESEARCH-NOTICES.md"]:
            text = (ROOT / name).read_text(encoding="utf-8")
            for author in ["Vittorio Castelli","Rishav Chakravarti","Mohamed Nasr","Rosario Uceda-Sosa","Rong Zhang"]:
                self.assertIn(author,text)
            self.assertIn("CDLA-Permissive-1.0",text)
            self.assertIn("wrapper",text)


if __name__ == "__main__":
    unittest.main()
