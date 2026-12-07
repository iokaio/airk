# SPDX-License-Identifier: Apache-2.0
"""The macOS Core ML graph derivation refuses anything but its pinned bytes."""
import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).parents[2]
SPEC = importlib.util.spec_from_file_location("airk_gte_coreml_package", ROOT / "scripts/package-workbench-model.py")
MODEL = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODEL)

SOURCE = b"publisher fp16 graph"
REWRITE = b"core ml placement graph"


def catalogs(directory, rewrite=REWRITE):
    rows = {"model_int8.onnx": b"int8", "model_fp16.onnx": SOURCE, "tokenizer.json": b"{}",
            "config.json": b"{}", "LICENSE-Apache-2.0.txt": b"license", "NOTICE.md": b"notice"}

    def write(name, fp16):
        document = {"schema": "airk.workbench.gte-catalog/1", "model": MODEL.MODEL,
                    "revision": MODEL.REVISION, "install_relative_dir": MODEL.DIRECTORY,
                    "files": [{"path": path, "bytes": len(fp16 if path == "model_fp16.onnx" else data),
                               "sha256": hashlib.sha256(fp16 if path == "model_fp16.onnx" else data).hexdigest()}
                              for path, data in rows.items()]}
        path = directory / name
        path.write_text(json.dumps(document), encoding="utf-8")
        return path

    return write("generic.json", SOURCE), write("macos.json", rewrite)


class CoreMlGraphDerivation(unittest.TestCase):
    def run_case(self, produced, python="python-with-onnx"):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            cache = root / "cache"
            cache.mkdir()
            (cache / "model_fp16.onnx").write_bytes(SOURCE)
            generic, macos = catalogs(root)
            calls = []

            def run(argv, **kwargs):
                calls.append(argv)
                Path(argv[-1]).write_bytes(produced)

            with (mock.patch.object(MODEL, "CATALOG", generic), mock.patch.object(MODEL, "MACOS_CATALOG", macos),
                  mock.patch.dict(MODEL.os.environ, {}, clear=False)):
                MODEL.os.environ.pop("AIRK_GTE_COREML_PYTHON", None)
                output = MODEL.coreml_graph(cache, python=python, run=run)
                return output.read_bytes(), calls, sorted(path.name for path in cache.iterdir())

    def test_matching_rewrite_is_cached_under_its_own_name(self):
        data, calls, names = self.run_case(REWRITE)
        self.assertEqual(data, REWRITE)
        self.assertEqual(calls[0][1:4], ["-I", "-B", str(MODEL.COREML_GRAPH_SCRIPT)])
        self.assertEqual(calls[0][4], "rewrite")
        self.assertEqual(names, ["model_fp16.onnx", "model_fp16_coreml.onnx"])

    def test_a_different_rewrite_refuses_and_leaves_no_cached_graph(self):
        with self.assertRaisesRegex(ValueError, "differs from its pinned SHA-256"):
            self.run_case(b"some other graph bytes!")

    def test_a_missing_interpreter_refuses(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            cache = root / "cache"
            cache.mkdir()
            (cache / "model_fp16.onnx").write_bytes(SOURCE)
            generic, macos = catalogs(root)
            with (mock.patch.object(MODEL, "CATALOG", generic), mock.patch.object(MODEL, "MACOS_CATALOG", macos),
                  mock.patch.dict(MODEL.os.environ, {"AIRK_GTE_COREML_PYTHON": ""})):
                with self.assertRaisesRegex(ValueError, "AIRK_GTE_COREML_PYTHON"):
                    MODEL.coreml_graph(cache)

    def test_a_changed_publisher_graph_refuses_before_rewriting(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            cache = root / "cache"
            cache.mkdir()
            (cache / "model_fp16.onnx").write_bytes(b"tampered graph")
            generic, macos = catalogs(root)
            run = mock.Mock()
            with mock.patch.object(MODEL, "CATALOG", generic), mock.patch.object(MODEL, "MACOS_CATALOG", macos):
                with self.assertRaises(ValueError):
                    MODEL.coreml_graph(cache, python="python", run=run)
            run.assert_not_called()

    def test_the_shipped_macos_catalog_differs_only_in_the_fp16_slot(self):
        generic = json.loads(MODEL.CATALOG.read_text(encoding="utf-8"))
        macos = json.loads(MODEL.MACOS_CATALOG.read_text(encoding="utf-8"))
        rows = lambda document: {row["path"]: (row["bytes"], row["sha256"]) for row in document["files"]}
        self.assertEqual(rows(macos)["model_fp16.onnx"],
                         (299850484, "3a6ba3ca8f917579e483f9db2699622bfbbd49003b83ea1f974abafb39c20f3f"))
        self.assertEqual({k: v for k, v in rows(macos).items() if k != "model_fp16.onnx"},
                         {k: v for k, v in rows(generic).items() if k != "model_fp16.onnx"})


if __name__ == "__main__":
    unittest.main()
