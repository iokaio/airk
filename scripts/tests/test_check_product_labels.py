# SPDX-License-Identifier: Apache-2.0
from contextlib import redirect_stderr
import io
from pathlib import Path
import runpy
import unittest
from unittest.mock import patch

GUARD = Path(__file__).resolve().parents[1] / "check-product-labels.py"


class ProductLabels(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.check = runpy.run_path(str(GUARD))

    def test_check_fails_on_planted_manifest_title(self):
        path = Path("packages/vscode/package.json")
        manifest = '{\n  "title": "AIRK Management (v2)"\n}\n'
        main = self.check["main"]
        output = io.StringIO()
        with (
            patch.dict(main.__globals__, {"product_files": lambda _root: iter((path,))}),
            patch.object(Path, "read_text", return_value=manifest),
            redirect_stderr(output),
        ):
            self.assertEqual(main([]), 1)
        self.assertIn("packages/vscode/package.json:2:", output.getvalue())

    def test_checks_template_split_and_jsx_labels(self):
        source = (
            'const title = ' + chr(96) + 'AIRK ${name} (v2)' + chr(96) + ';\n'
            'const other = "AIRK Management (" + /* label */ "v" + "2)";\n'
            'const tab = <button>Management (v2)</button>;\n'
        )
        offsets = self.check["source_offsets"](Path("packages/ui/src/screen.tsx"), source)
        self.assertEqual({source.count("\n", 0, offset) + 1 for offset in offsets}, {1, 2, 3})

    def test_rust_comments_and_tests_are_excluded(self):
        source = (
            '// Old title: "AIRK Management (v2)"\n'
            '/* outer /* inner */ "AIRK Management (v2)" */\n'
            '#[cfg(test)]\n'
            'mod tests { const LABEL: &str = "AIRK Management (v2)"; }\n'
            'fn production() { println!(r#"AIRK Management (v2)"#); }\n'
            'const NEXT: &str = concat!("AIRK Management (", "v2)");\n'
        )
        offsets = self.check["source_offsets"](Path("crates/airk-cli/src/output.rs"), source)
        self.assertEqual({source.count("\n", 0, offset) + 1 for offset in offsets}, {5, 6})

    def test_code_and_markup_comments_are_excluded(self):
        for path, source in (
            ("packages/admin/src/view.ts", '/* "AIRK (v2)" */\n// "AIRK (v2)"\nshow(v2);\n'),
            ("site/index.html", '<!-- <h1>AIRK (v2)</h1> -->\n<h1>AIRK Management</h1>\n'),
            ("site/index.html", '<script>/* "AIRK (v2)" */</script>\n<h1>AIRK Help</h1>\n'),
            ("docs/product/help.md", '<!-- AIRK (v2) -->\n# AIRK Help\n'),
        ):
            with self.subTest(path=path):
                self.assertEqual(list(self.check["source_offsets"](Path(path), source)), [])


if __name__ == "__main__":
    unittest.main()
