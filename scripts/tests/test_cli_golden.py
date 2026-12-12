# SPDX-License-Identifier: Apache-2.0
"""Golden capture must normalize machine paths and compare outputs exactly."""
from hashlib import sha256
import importlib.util
import json
import os
from pathlib import Path
import re
import sys
import tempfile
import unittest
import unittest.mock

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("cli_golden", ROOT / "scripts" / "dev" / "cli_golden.py")
GOLDEN = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(GOLDEN)


def python_case(case_id, code, stdin=None):
    return {"id": case_id, "argv": ["-c", code], "stdin": stdin}


class CliGolden(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.root = Path(self.temporary.name)

    def tearDown(self):
        self.temporary.cleanup()

    def cases(self, *cases, rules=()):
        path = self.root / "cases.json"
        path.write_text(json.dumps({"schema": GOLDEN.CASES_SCHEMA, "normalize": list(rules),
                                    "cases": list(cases)}), encoding="utf-8")
        return path

    def capture(self, cases, name="out.json"):
        out = self.root / name
        GOLDEN.capture(sys.executable, cases, out, fixture_base=self.root / "work")
        return json.loads(out.read_text(encoding="utf-8")), out

    def test_each_case_runs_without_and_with_json_errors(self):
        cases = self.cases(python_case("format", "import os;print(os.environ.get('AIRK_ERROR_FORMAT'))"))
        golden, _ = self.capture(cases)
        self.assertEqual(golden["schema"], GOLDEN.GOLDEN_SCHEMA)
        self.assertEqual([(c["error_format"], c["stdout"].strip()) for c in golden["cases"]],
                         [(False, "None"), (True, "json")])

    def test_machine_paths_and_placeholders_are_normalized(self):
        code = "import os,sys;print(os.getcwd());print(sys.argv[1]);print(sys.executable)"
        cases = self.cases({"id": "paths", "argv": ["-c", code, "{install_empty}"]})
        golden, _ = self.capture(cases)
        text = golden["cases"][0]["stdout"]
        self.assertIn("<FIXTURE>", text)
        self.assertIn("<BINARY>", text)
        self.assertNotIn(str(self.root), text)
        self.assertNotIn(str(Path.home()), text)

    def test_owner_folders_and_stdin_are_prepared(self):
        code = "import os,sys;print(sorted(os.listdir('.')));print(sys.stdin.read())"
        golden, _ = self.capture(self.cases(python_case("fixture", code, stdin="hello")))
        self.assertIn("'control', 'data', 'install-empty', 'measurement.json', 'src'",
                      golden["cases"][0]["stdout"])
        self.assertIn("hello", golden["cases"][0]["stdout"])

    def test_inherited_airk_variables_are_removed(self):
        code = "import os;print(sorted(k for k in os.environ if k.startswith('AIRK_')))"
        with unittest.mock.patch.dict(os.environ, {"AIRK_LEAK_TEST": "1"}):
            golden, _ = self.capture(self.cases(python_case("env", code)))
        self.assertEqual(golden["cases"][0]["stdout"].strip(), "[]")

    def test_non_utf8_output_is_kept_as_base64(self):
        golden, _ = self.capture(self.cases(python_case("bytes", "import sys;sys.stdout.buffer.write(b'\\xff')")))
        self.assertEqual(golden["cases"][0]["stdout_encoding"], "base64")
        self.assertEqual(golden["cases"][0]["stdout"], "/w==")

    def test_reviewed_normalization_rules_apply(self):
        cases = self.cases(python_case("timing", "print('took 123 ms')"),
                           rules=[{"pattern": r"\d+ ms", "replacement": "<MS> ms"}])
        golden, _ = self.capture(cases)
        self.assertEqual(golden["cases"][0]["stdout"].strip(), "took <MS> ms")

    def test_compare_detects_changes_and_honors_replacements(self):
        cases = self.cases(python_case("hello", "print('airk says hi')"))
        _, first = self.capture(cases, "first.json")
        _, second = self.capture(cases, "second.json")
        self.assertEqual(GOLDEN.compare(first, second), [])
        changed = self.cases(python_case("hello", "print('airksvc says hi')"))
        _, third = self.capture(changed, "third.json")
        self.assertTrue(GOLDEN.compare(first, third))
        self.assertEqual(GOLDEN.compare(first, third, [("airk says", "airksvc says")]), [])

    def test_compare_reports_missing_and_unexpected_cases(self):
        _, first = self.capture(self.cases(python_case("a", "print(1)")), "a.json")
        _, second = self.capture(self.cases(python_case("b", "print(1)")), "b.json")
        problems = GOLDEN.compare(first, second)
        self.assertTrue(any(p.startswith("missing case") for p in problems))
        self.assertTrue(any(p.startswith("unexpected case") for p in problems))

    def test_cases_must_have_unique_ids(self):
        with self.assertRaises(ValueError):
            GOLDEN.load_cases(self.cases(python_case("same", "1"), python_case("same", "2")))

    def test_committed_cases_file_is_valid(self):
        document = GOLDEN.load_cases(ROOT / "fixtures" / "cli-golden" / "cases.json")
        names = set(GOLDEN.placeholders(Path("base")))
        for case in document["cases"]:
            for part in case["argv"]:
                part.format(**{name: "x" for name in names})


    def test_committed_windows_golden_covers_each_reviewed_case_in_both_error_modes(self):
        root = ROOT / "fixtures" / "cli-golden"
        cases = GOLDEN.load_cases(root / "cases.json")["cases"]
        captured = json.loads((root / "windows" / "airk.json").read_bytes())
        self.assertEqual(captured["schema"], GOLDEN.GOLDEN_SCHEMA)
        self.assertEqual(captured["program"], "airk")
        self.assertEqual(captured["platform"], "win32")
        expected = [(case["id"], case["argv"], case.get("stdin"), error_format)
                    for case in cases for error_format in (False, True)]
        actual = [(row["id"], row["argv"], row["stdin"], row["error_format"])
                  for row in captured["cases"]]
        self.assertEqual(actual, expected)

    def test_retained_windows_golden_rows_match_the_reviewed_captures(self):
        # 58 original rows from b3279d989 plus both model-catalog rows captured with
        # AIRK_PRINT_MODEL_CATALOG_FIXTURES=1 and airkctl_model_catalog_matches_airk.
        # The digest keeps this check independent of Git history on shallow CI checkouts.
        preserved = {
            "model-catalog",
            "service-legacy-list-missing",
            "service-logs-json",
            "service-logs-missing-text",
            "service-prepare-registration",
            "service-record-error-missing",
            "tools-call-help",
            "tools-call-status-missing",
            "tools-help-capabilities",
            "tools-help-changes",
            "tools-help-code-facts",
            "tools-help-context",
            "tools-help-diagnostics",
            "tools-help-document-facts",
            "tools-help-file-info",
            "tools-help-help",
            "tools-help-imports",
            "tools-help-list-files",
            "tools-help-outline",
            "tools-help-parse",
            "tools-help-projects",
            "tools-help-query-scope",
            "tools-help-read-file",
            "tools-help-references",
            "tools-help-relationships",
            "tools-help-search",
            "tools-help-status",
            "tools-help-symbols",
            "tools-list-json",
            "usage-import-preview",
        }
        text = (ROOT / "fixtures" / "cli-golden" / "windows" / "airk.json").read_bytes().decode("utf-8")
        decoder = json.JSONDecoder()
        separator = re.compile(r"[\s,]*")
        marker = '"cases": ['
        offset = text.index(marker) + len(marker)
        rows = []
        for _ in json.loads(text)["cases"]:
            start = separator.match(text, offset).end()
            row, offset = decoder.raw_decode(text, start)
            if row["id"] in preserved:
                rows.append(((row["id"], row["error_format"]), text[start:offset].encode("utf-8")))
        expected = {(case, mode) for case in preserved for mode in (False, True)}
        self.assertCountEqual([identity for identity, _ in rows], expected)
        self.assertEqual(sha256(b"".join(data for _, data in rows)).hexdigest(),
                         "25b5f5bc757c999fc1d8b48cd03a90ee6ba8ac5286956017428cf895b490b2a9")


class Differential(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.root = Path(self.temporary.name)

    def tearDown(self):
        self.temporary.cleanup()

    def cases(self, *cases, replace=()):
        path = self.root / "differential.json"
        path.write_text(json.dumps({"schema": GOLDEN.DIFFERENTIAL_SCHEMA, "service": False,
                                    "replace": [{"old": o, "new": n} for o, n in replace],
                                    "cases": list(cases)}), encoding="utf-8")
        return path

    def run_pair(self, cases):
        return GOLDEN.differential(sys.executable, sys.executable, cases, fixture_base=self.root / "work")

    def test_equal_outputs_compare_equal(self):
        code = ["-c", "import os;print(os.getcwd())"]
        problems, results = self.run_pair(self.cases({"id": "same", "old": code, "new": code}))
        self.assertEqual(problems, [])
        self.assertTrue(results[0]["equal"])

    def test_differences_are_reported_per_stream(self):
        problems, results = self.run_pair(self.cases(
            {"id": "out", "old": ["-c", "print(1)"], "new": ["-c", "print(2)"]},
            {"id": "exit", "old": ["-c", "raise SystemExit(0)"], "new": ["-c", "raise SystemExit(5)"]}))
        self.assertIn("out stdout differs", problems)
        self.assertIn("exit exit differs", problems)
        self.assertFalse(results[0]["equal"])

    def test_reviewed_renames_apply_to_the_old_side(self):
        problems, _ = self.run_pair(self.cases(
            {"id": "renamed", "old": ["-c", "print('run airk service start')"],
             "new": ["-c", "print('run airk service start')"]},
            replace=[("airk service", "airk service")]))
        self.assertEqual(problems, [])

    def test_case_files_need_the_schema_and_unique_ids(self):
        path = self.root / "bad.json"
        path.write_text(json.dumps({"schema": "other", "cases": [{"id": "a", "old": [], "new": []}]}))
        with self.assertRaises(ValueError):
            GOLDEN.differential(sys.executable, sys.executable, path)
        twice = self.cases({"id": "a", "old": ["-c", "1"], "new": ["-c", "1"]},
                           {"id": "a", "old": ["-c", "1"], "new": ["-c", "1"]})
        with self.assertRaises(ValueError):
            GOLDEN.differential(sys.executable, sys.executable, twice)

    def test_committed_differential_case_files_are_valid(self):
        names = set(GOLDEN.placeholders(Path("base")))
        files = sorted((ROOT / "fixtures" / "cli-golden" / "differential").glob("*.json"))
        self.assertTrue(files)
        for path in files:
            document = json.loads(path.read_text(encoding="utf-8"))
            self.assertEqual(document["schema"], GOLDEN.DIFFERENTIAL_SCHEMA, path.name)
            ids = [case["id"] for case in document["cases"]]
            self.assertEqual(len(ids), len(set(ids)), path.name)
            for case in document["cases"]:
                for part in case["old"] + case["new"]:
                    part.format(**{name: "x" for name in names})
            for pair in document.get("replace", []):
                self.assertTrue(pair["old"] and pair["new"], path.name)


if __name__ == "__main__":
    unittest.main()
