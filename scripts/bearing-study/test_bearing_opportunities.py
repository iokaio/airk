# SPDX-License-Identifier: Apache-2.0
"""Synthetic replay fixtures. No retained study files or actor calls."""
from hashlib import sha256
import json
import os
from pathlib import Path
import tempfile
import unittest

from bearing_opportunities import (
    Dotnet, Event, EvidenceError, FAILURE, RUN, Call, capture_start_bound, coding_session, project_sources, replay_session,
    transcript, verified_receipt,
)
from bearing_opportunity_python import python_links


WORK = Path("fictional/work")
MODULE = "clients/python/src/notebook/cursor.py"
TEST = "tests/test_cursor.py"
FAILURE_ID = TEST + "::test_step"
SOURCE = "def step():\n    return 1\n"
WITNESS = "    assert go() == 1"
TEST_SOURCE = "from notebook.cursor import step as go\n\ndef test_step():\n" + WITNESS + "\n"
BASE = {MODULE: SOURCE, TEST: TEST_SOURCE}


def req(name, args, ident):
    return {"type": "tool_use", "id": ident, "name": name, "input": args}


def result(ident, content, error=False):
    return {"type": "tool_result", "tool_use_id": ident, "content": content, "is_error": error}


def recorded(*rounds):
    return transcript(json.dumps({"message": {"content": blocks}}) for blocks in rounds)


def edit(ident="edit", path=MODULE, old="return 1", new="return 2"):
    return req("Edit", {"file_path": str(WORK / path), "old_string": old, "new_string": new}, ident)


def fail(ident="run"):
    return result(ident, f"Test exit 1\nFAILED {FAILURE_ID} - AssertionError\n", True)


def classify(call, _, replay):
    return python_links(replay.files, replay.base, set(FAILURE["pytest"].findall(call.result)), [TEST])


class ReplayTests(unittest.TestCase):
    def measure(self, *rounds):
        return replay_session(recorded(*rounds), WORK, BASE, classify)

    def test_failure_before_and_after_edit_and_later_read(self):
        self.assertEqual(self.measure(
            [req(RUN, {}, "first")], [fail("first")],
            [edit()], [result("edit", "updated")],
            [req(RUN, {}, "run")], [fail()],
            [req("Read", {"file_path": str(WORK / TEST)}, "read")], [result("read", f"4\t{WITNESS}")],
        ), [Event("opening", text_unseen=True)])

    def test_read_response_before_failure_shows_line(self):
        self.assertEqual(self.measure(
            [edit()], [result("edit", "updated")],
            [req(RUN, {}, "run"), req("Read", {"file_path": str(WORK / TEST)}, "read")],
            [result("read", f"4\t{WITNESS}"), fail()],
        ), [Event("shown")])

    def test_read_with_wrong_line_counts_only_for_text_exposure(self):
        self.assertEqual(self.measure(
            [edit()], [result("edit", "updated")],
            [req("Read", {"file_path": str(WORK / TEST)}, "read")], [result("read", f"2\t{WITNESS}")],
            [req(RUN, {}, "run")], [fail()],
        ), [Event("opening")])

    def test_text_rule_matches_complete_prior_lines_from_another_file(self):
        self.assertEqual(self.measure(
            [edit()], [result("edit", "updated")],
            [req("Grep", {"output_mode": "content"}, "fragment")],
            [result("fragment", "tests/another.py:5:assert go()")],
            [req(RUN, {}, "first")], [fail("first")],
            [req("Grep", {"output_mode": "content"}, "complete")],
            [result("complete", f"tests/another.py:6:{WITNESS.strip()}")],
            [req(RUN, {}, "run")], [fail()],
        ), [Event("opening", text_unseen=True), Event("opening")])

    def test_grep_context_survives_a_line_insertion(self):
        self.assertEqual(self.measure(
            [req("Grep", {"output_mode": "content"}, "grep")], [result("grep", f"{TEST}-4-{WITNESS}")],
            [edit(), edit("insert", TEST, "def test_step", "# note\ndef test_step")],
            [result("edit", "updated"), result("insert", "updated")],
            [req(RUN, {}, "run")], [fail()],
        ), [Event("shown")])

    def test_parallel_edit_is_not_available_when_runner_starts(self):
        self.assertEqual(self.measure(
            [edit()], [result("edit", "updated")],
            [req(RUN, {}, "run"), edit("late", MODULE, "return 2", "return 3")],
            [result("late", "updated"), fail()],
        ), [Event("overlapping_edit")])

    def test_verified_launch_bound_orders_a_same_batch_edit(self):
        calls = recorded([edit(), req(RUN, {}, "run")], [result("edit", "updated"), fail()])
        calls[0].returned_at = 2.0
        self.assertEqual(
            replay_session(calls, WORK, BASE, classify, lambda call, number: (None, 3.0)),
            [Event("opening", text_unseen=True)],
        )
        self.assertEqual(
            replay_session(calls, WORK, BASE, classify, lambda call, number: (None, 1.0)),
            [],
        )

    def test_failed_or_missing_edits_do_not_admit_sessions(self):
        calls = recorded([edit(), edit("missing")], [result("edit", "denied", True)])
        self.assertFalse(coding_session(calls))

    def test_unreplayable_old_string_refuses_the_event(self):
        self.assertEqual(self.measure(
            [edit(old="unseen")], [result("edit", "updated")], [req(RUN, {}, "run")], [fail()],
        ), [Event("edit_unreplayable")])

    def test_reverting_a_previous_edit_does_not_count_as_a_current_change(self):
        self.assertEqual(self.measure(
            [edit()], [result("edit", "updated")], [edit("revert", MODULE, "return 2", "return 1")],
            [result("revert", "updated")], [req(RUN, {}, "run")], [fail()],
        ), [Event("no_resolved_changed_reference")])

    def test_edit_after_failure_cannot_supply_the_missing_reference(self):
        self.assertEqual(self.measure(
            [req("Write", {"file_path": str(WORK / "note.md"), "content": "An edit."}, "note")],
            [result("note", "created")], [req(RUN, {}, "run")], [fail()],
            [edit()], [result("edit", "updated")],
        ), [Event("no_resolved_changed_reference")])


class BindingTests(unittest.TestCase):
    def bound(self, source, test=TEST_SOURCE, failures=(FAILURE_ID,), selected=(TEST,)):
        return python_links({MODULE: source, TEST: test}, BASE, failures, selected)

    def test_duplicate_name_and_wrong_target_are_refused(self):
        self.assertEqual(self.bound(SOURCE, TEST_SOURCE * 2)[1], "no_unique_test_definition")
        self.assertEqual(self.bound(SOURCE, selected=("tests/test_other.py",))[1], "no_unique_test_definition")

    def test_shadowing_and_literal_only_matches_do_not_count(self):
        for test in (TEST_SOURCE.replace("test_step():", "test_step(go):"),
                     TEST_SOURCE.replace("go()", '"go"'), TEST_SOURCE.replace("test_step():", "test_step():\n    go = other")):
            with self.subTest(test=test):
                self.assertEqual(self.bound(SOURCE.replace("1", "2"), test)[0], set())

    def test_pytest_parameter_names_are_mapped_to_the_definition(self):
        raw = f"FAILED {FAILURE_ID}[literal :: value] - AssertionError\n"
        self.assertEqual(FAILURE["pytest"].findall(raw), [FAILURE_ID])

    def test_only_a_receiver_of_the_edited_class_resolves_the_member(self):
        old = "class Page:\n    def step(self):\n        return 1\n"
        new = old.replace("return 1", "return 2")
        test = "from notebook.cursor import Page\ndef test_step():\n    page = Page()\n    assert page.step()\n"
        before = {MODULE: old, TEST: test}
        self.assertEqual(python_links({MODULE: new, TEST: test}, before, [FAILURE_ID], [TEST])[0], {(TEST, 4)})
        shadowed = test.replace("page = Page()", "page = other_page()")
        self.assertFalse(python_links({MODULE: new, TEST: shadowed}, before, [FAILURE_ID], [TEST])[0])

    def test_test_file_can_reference_an_edited_local_helper(self):
        old = "def helper():\n    return 1\n\ndef test_step():\n    assert helper()\n"
        edited = old.replace("return 1", "return 2")
        self.assertEqual(python_links({TEST: edited}, {TEST: old}, [FAILURE_ID], [TEST])[0], {(TEST, 5)})

    def test_dotnet_project_references_are_scoped_and_ambiguous_globs_refused(self):
        app = "src/App.csproj"
        target = "tests/Tests.csproj"
        simple = '<Project Sdk="Microsoft.NET.Sdk">{}</Project>'
        sources = {
            target: simple.format('<ItemGroup><ProjectReference Include="../src/App.csproj"/></ItemGroup>'),
            app: simple.format(""), "src/Counter.cs": "", "tests/CounterTests.cs": "",
            "other/CounterTests.cs": "",
        }
        self.assertEqual(project_sources(target, sources), ({"tests/CounterTests.cs"}, {app: {"src/Counter.cs"}}))
        sources[target] = simple.format('<ItemGroup><Compile Include="../other/*.cs"/></ItemGroup>')
        with self.assertRaisesRegex(EvidenceError, "project_scope"):
            project_sources(target, sources)


class ReceiptTests(unittest.TestCase):
    def test_raw_receipt_and_stream_response_must_agree(self):
        raw = f"FAILED {FAILURE_ID} - AssertionError\n".encode()
        report = {"exit_code": 1, "kind": "pytest", "selectors": [TEST], "sha256": sha256(raw).hexdigest(),
                  "raw_bytes": len(raw), "display_truncated": False}
        call = Call(RUN, {}, (0, 0), (1, 0), "Test exit 1\n" + raw.decode(), True)
        with tempfile.TemporaryDirectory() as directory:
            folder = Path(directory)
            receipt = folder / "verification" / "1"
            receipt.mkdir(parents=True)
            (receipt / "output.log").write_bytes(raw)
            (receipt / "result.json").write_text(json.dumps(report), encoding="utf-8")
            self.assertEqual(verified_receipt(folder, call, 1, report, {"kind": "pytest", "modules": [TEST]}),
                             (report, raw.decode()))
            call.result = "Test exit 1\nSomething from a different run.\n"
            with self.assertRaisesRegex(EvidenceError, "receipt_display_mismatch"):
                verified_receipt(folder, call, 1, report, {"kind": "pytest", "modules": [TEST]})

    def test_bounded_timing_requires_original_capture_timestamp(self):
        call = Call(RUN, {}, (0, 0), returned_at=50.0)
        with tempfile.TemporaryDirectory() as directory:
            log = Path(directory) / "output.log"
            log.touch()
            self.assertIsNone(capture_start_bound(log, call, {"seconds": 5}))
            os.utime(log, (48, 48))
            self.assertAlmostEqual(capture_start_bound(log, call, {"seconds": 5}), 42.998)


@unittest.skipUnless(os.environ.get("BEARING_OPPORTUNITY_DOTNET"), "set BEARING_OPPORTUNITY_DOTNET to the built DLL")
class DotnetTests(unittest.TestCase):
    def test_exact_target_overload_and_witness(self):
        finder = Dotnet(Path(os.environ["BEARING_OPPORTUNITY_DOTNET"]))
        self.addCleanup(finder.close)
        project = '<Project Sdk="Microsoft.NET.Sdk"/>'
        path = "tests/Counter.cs"
        target = "tests/Test.csproj"
        test = "namespace Fiction; class CounterTests { [Fact] void Counts() { Counter.Step(1); } }"
        other = "namespace Fiction; class CounterTests { [Fact] void Counts() {} }"
        old = "class Counter { public static int Step(int n) => 1; public static int Step(string s) => 1; }"
        before = {target: project, path: old, "tests/CounterTests.cs": test, "other/CounterTests.cs": other}
        files = before | {path: old.replace("=> 1;", "=> 2;", 1)}
        found, _ = finder.resolve(target, files, before, {"Fiction.CounterTests.Counts"})
        self.assertEqual(found, {("tests/CounterTests.cs", 1)})
        files[path] = old.replace("string s) => 1;", "string s) => 2;")
        self.assertFalse(finder.resolve(target, files, before, {"Fiction.CounterTests.Counts"})[0])
        files[path] = old.replace("=> 1;", "=> 2;", 1)
        files["tests/Duplicate.cs"] = other
        self.assertEqual(finder.resolve(target, files, before, {"Fiction.CounterTests.Counts"})[1],
                         "no_unique_test_definition")

    def test_custom_test_requires_a_frame_inside_its_unique_definition(self):
        finder = Dotnet(Path(os.environ["BEARING_OPPORTUNITY_DOTNET"]))
        self.addCleanup(finder.close)
        target = "tests/Test.csproj"
        path = "tests/Test.cs"
        name = "Fiction.Usage.Counts"
        before = {target: '<Project Sdk="Microsoft.NET.Sdk"/>',
                  path: "namespace Fiction;\nclass Usage {\n[CustomFact] void Counts() { Value(); }\n"
                        "int Value() => 1;\n}"}
        files = before | {path: before[path].replace("=> 1", "=> 2")}
        self.assertFalse(finder.resolve(target, files, before, {name}, [(name, path, 4)])[0])
        self.assertEqual(finder.resolve(target, files, before, {name}, [(name, path, 3)])[0], {(path, 3)})
