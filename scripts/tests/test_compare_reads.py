# SPDX-License-Identifier: Apache-2.0
"""Comparison controls for the installed suite's retained read envelopes."""
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

SCRIPTS = Path(__file__).parents[1]

SPEC = importlib.util.spec_from_file_location("compare_reads", SCRIPTS / "integrated-suite" / "compare-reads.py")
COMPARE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(COMPARE)


def envelope(fingerprint, scope_digest, *, generation=54, revision=43, observed=1):
    body = {
        "generation": generation,
        "observed_unix_ms": observed,
        "request_id": f"request-{observed}",
        "publication": {"token": f"airk-r1:fictional:{generation}"},
        "scope_observation": {
            "schema": 1, "qualifier": "selected_subset", "fingerprint": fingerprint,
            "selection": {"owner": "agent", "scope_identity": "c" * 64, "catalog_revision": revision},
            "members": [{"index_id": "idx_fictional", "memberships": [], "policy_digest": None,
                         "policy_epoch": 0, "source_revision": 2, "source_root_ids": ["src_fictional"]}],
        },
        "source_verification": {"schema": "airk.saved-source-verification/1",
                                "scope_digest": scope_digest, "selection_digest": scope_digest},
        "hits": [{"path": "a.rs", "line": 3}],
    }
    return {"content": [{"type": "text", "text": json.dumps(body)}], "isError": False, "structuredContent": body}


class TextComparisonTests(unittest.TestCase):
    def run_same(self, before, after):
        with tempfile.TemporaryDirectory() as directory:
            paths = [Path(directory) / name for name in ("before.json", "after.json")]
            for path, value in zip(paths, (before, after)):
                path.write_text(json.dumps(value), encoding="utf-8")
            COMPARE.check_text([str(path) for path in paths])

    def test_new_service_instance_grant_digests_match(self):
        self.run_same(envelope("a" * 64, "1" * 64, observed=1), envelope("b" * 64, "2" * 64, observed=2))

    def test_scope_members_selection_and_results_stay_exact(self):
        before = envelope("a" * 64, "1" * 64)
        for after in (envelope("b" * 64, "2" * 64, revision=44), envelope("b" * 64, "2" * 64, generation=55)):
            with self.assertRaises(ValueError):
                self.run_same(before, after)
        changed = envelope("b" * 64, "2" * 64)
        for copy in (json.loads(changed["content"][0]["text"]), changed["structuredContent"]):
            copy["scope_observation"]["members"][0]["source_revision"] = 3
        changed["content"][0]["text"] = json.dumps(changed["structuredContent"])
        with self.assertRaisesRegex(ValueError, "members/0/source_revision"):
            self.run_same(before, changed)

    def test_digest_shape_is_still_checked(self):
        with self.assertRaisesRegex(ValueError, "Invalid read-owner digest"):
            self.run_same(envelope("a" * 64, "1" * 64), envelope("not-a-digest", "2" * 64))

    def test_reads_without_scope_compare_exactly_after_timing(self):
        self.run_same({"pages": [{"items": [1], "observed_unix_ms": 1}]},
                      {"pages": [{"items": [1], "observed_unix_ms": 2}]})
        with self.assertRaises(ValueError):
            self.run_same({"pages": [{"items": [1]}]}, {"pages": [{"items": [2]}]})


INDEX, OTHER = "idx_" + "1" * 32, "idx_" + "2" * 32


def native_search(*, folders=1, rows=2, token="p_01"):
    """One fictional owner read reply, as the service gives it to the browser."""
    members = [{"index_id": index, "name": name, "revision": f"airk-r1:{name}:3"}
               for index, name in ((INDEX, "Exporter"), (OTHER, "Specs"))[:folders]]
    results = [{
        "at": {"index_id": members[row % folders]["index_id"], "source_root_id": "src_" + "3" * 32, "path": f"src/{row}.rs"},
        "path": f"src/{row}.rs", "revision": members[row % folders]["revision"], "content_hash": "8" * 64,
        "category": "code", "hit": "definition", "text": f"fn payout_{row}() {{",
        "citation": {"location": {"Lines": {"start": 4, "end": 4 + row}}},
    } for row in range(rows)]
    reply = {
        "status": {"scope": "folder:Exporter" if folders == 1 else "group:Payments", "members": members,
                   "selection": {"kind": "whole"}, "coverage": "complete"},
        "result": {"op": "search", "output": {
            "results": results, "total": {"kind": "exact", "count": 5 if rows else 0},
            "verification": [{"at": dict(row["at"]), "check": "matched"} for row in results]}},
        "context": {"scope": "7" * 64, "publications": [
            {"index_id": member["index_id"], "revision": member["revision"]} for member in members]},
    }
    if token:
        reply["continuation"] = token
    return reply


def native_code():
    reply = native_search(rows=0, token=None)
    reply["result"] = {"op": "read", "output": {
        "kind": "code", "path": "src/0.rs", "lines": {"start": 9, "end": 11}, "total_lines": 40,
        "text": "fn payout_0() {\n\n}\n"}}
    return reply


def cli_document(reply):
    return {"schema": "airk.cli/1", "ok": True, "command": reply["result"]["op"], "data": json.loads(json.dumps(
        {**reply["status"], **reply["result"]["output"],
         **({"continuation": reply["continuation"]} if "continuation" in reply else {})}))}


class EvidenceTests(unittest.TestCase):
    """4.8 and the text form: one owner read by the CLI, by the browser and for a person."""

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def saved(self, name, value):
        path = self.root / name
        path.write_text(value if isinstance(value, str) else json.dumps(value), encoding="utf-8")
        return str(path)

    def compare(self, reply, document=None, *, paged=None, operation=None):
        observed = {"request": {"operation": {"op": operation or reply["result"]["op"]}},
                    "paged": ("continuation" in reply) if paged is None else paged,
                    "reply": {"status": "evidence_read", "reply": reply}}
        COMPARE.check_evidence(["case", self.saved("cli.json", document or cli_document(reply)),
                                self.saved("browser.json", {"reads": {"case": observed}})])

    def test_the_cli_and_browser_owner_replies_must_be_equal_in_every_field(self):
        self.compare(native_search())
        self.compare(native_search(folders=2, token=None))
        self.compare(native_code())
        changes = {
            "/coverage": lambda data: data.update(coverage="partial"),
            "/members/0/revision": lambda data: data["members"][0].update(revision="airk-r1:Exporter:4"),
            "/results/1/citation/location/Lines/end": lambda data: data["results"][1]["citation"]["location"]["Lines"].update(end=9),
            "/total/count": lambda data: data["total"].update(count=6),
            "/continuation": lambda data: data.update(continuation="p_02"),
            "/index_freshness": lambda data: data.update(index_freshness="current"),
        }
        for path, change in changes.items():
            document = cli_document(native_search())
            change(document["data"])
            with self.subTest(path), self.assertRaisesRegex(ValueError, "differ at: " + path):
                self.compare(native_search(), document)

    def owner_reads(self, browser, cli, *, summaries=None):
        """The browser's reply and the later CLI reply, each with one folder of the given freshness."""
        reply = native_search()
        reply["status"]["folders"] = [{"index_id": INDEX, "describes": "folder", **browser}]
        document = cli_document(reply)
        document["data"]["folders"] = [{"index_id": INDEX, "describes": "folder", **cli}]
        first, second = summaries or (browser["state"], cli["state"])
        reply["status"]["index_freshness"], document["data"]["index_freshness"] = first, second
        self.compare(reply, document)

    UNWATCHED = {"state": "unknown", "reason": "unwatched", "checked_unix_ms": 100, "last_reconciled_unix_ms": 50}

    def test_two_owner_reads_may_date_the_same_freshness_differently(self):
        self.owner_reads(self.UNWATCHED, {**self.UNWATCHED, "checked_unix_ms": 200})

    def test_freshness_must_match_without_a_reconciliation_between_the_reads(self):
        later = {**self.UNWATCHED, "checked_unix_ms": 200}
        current = {"state": "current", "checked_unix_ms": 50, "last_reconciled_unix_ms": 50}
        changes = {
            # The browser claims an old reconciliation still covers the folder, or the CLI does.
            "the browser says current": (current, later),
            "the CLI says current": (self.UNWATCHED, current),
            "a changed reason": (self.UNWATCHED, {**later, "reason": "evidence_unavailable"}),
            "a missing reason": (self.UNWATCHED, {name: value for name, value in later.items() if name != "reason"}),
            "a missing reconciliation": (self.UNWATCHED, {name: value for name, value in later.items()
                                                          if name != "last_reconciled_unix_ms"}),
        }
        for name, (browser, cli) in changes.items():
            with self.subTest(name), self.assertRaisesRegex(ValueError, "differ at: /"):
                self.owner_reads(browser, cli)
        with self.assertRaisesRegex(ValueError, "/index_freshness"):
            self.owner_reads(self.UNWATCHED, later, summaries=("current", "unknown"))

    def test_a_reconciliation_between_the_reads_may_change_that_folders_freshness(self):
        browser = {"state": "unknown", "reason": "evidence_unavailable", "checked_unix_ms": 100}
        cli = {"state": "current", "checked_unix_ms": 150, "last_reconciled_unix_ms": 150}
        self.owner_reads(browser, cli)
        # Each reply's summary must still add up to its own folders.
        with self.assertRaisesRegex(ValueError, "/index_freshness"):
            self.owner_reads(browser, cli, summaries=("unknown", "refreshing"))
        # The browser reads first, so a reconciliation that only it names explains nothing.
        with self.assertRaisesRegex(ValueError, "/folders/0/state"):
            self.owner_reads({**cli, "checked_unix_ms": 100}, {**browser, "checked_unix_ms": 90})

    def test_job_changes_and_failure_may_differ_only_across_a_reconciliation(self):
        browser = {"state": "refreshing", "checked_unix_ms": 100, "changes": 2,
                   "job": {"id": "job_browser", "state": "running"}, "failure": "source_unavailable"}
        cli = {"state": "current", "checked_unix_ms": 150, "last_reconciled_unix_ms": 150}
        self.owner_reads(browser, cli)
        same_moment = {"state": "refreshing", "checked_unix_ms": 100}
        for name in ("changes", "job", "failure"):
            with self.subTest(name), self.assertRaisesRegex(ValueError, f"/folders/0/{name}"):
                self.owner_reads({**same_moment, name: browser[name]}, {**same_moment, "checked_unix_ms": 200})

    def test_an_undated_read_opens_no_allowance(self):
        browser = {"state": "unknown", "checked_unix_ms": 100}
        cli = {"state": "current", "checked_unix_ms": 150, "last_reconciled_unix_ms": 150}
        undated = lambda folder: {name: value for name, value in folder.items() if name != "checked_unix_ms"}
        reads = {
            "the browser dates zero": ({**browser, "checked_unix_ms": 0}, cli),
            "the browser has no date": (undated(browser), cli),
            "the CLI dates zero": (browser, {**cli, "checked_unix_ms": 0}),
            "the CLI has no date": (browser, undated(cli)),
        }
        for name, (first, second) in reads.items():
            with self.subTest(name), self.assertRaisesRegex(ValueError, "/folders/0/state"):
                self.owner_reads(first, second)

    def test_a_reconciliation_does_not_excuse_another_folder_identity(self):
        reply = native_search()
        reply["status"]["folders"] = [{"index_id": INDEX, "state": "unknown", "checked_unix_ms": 100}]
        document = cli_document(reply)
        document["data"]["folders"] = [{"index_id": OTHER, "state": "current", "checked_unix_ms": 150,
                                        "last_reconciled_unix_ms": 150}]
        with self.assertRaisesRegex(ValueError, "/folders/0/index_id"):
            self.compare(reply, document)

    def test_the_exact_refs_hint_is_allowed_after_code_but_not_as_a_result(self):
        reply = native_code()
        reply["result"]["output"]["ref"] = "ref_code"
        machine = self.saved("machine.json", cli_document(reply))
        hint = "Refs  --json and --markdown give each citation a reference for airk read --ref and airk verify."
        report = self.text(reply)
        self.saved("text.txt", report + "\n" + hint + "\n")
        COMPARE.check_evidence_text([str(self.root / "text.txt"), machine])
        for changed in (report + hint + "\n" + hint, report + "Refs  an unrelated line", hint + "\n" + report):
            with self.assertRaises(ValueError):
                COMPARE.check_evidence_text([self.saved("text.txt", changed), machine])

    def test_search_text_places_the_refs_hint_before_pagination(self):
        reply = native_search(folders=2)
        reply["result"]["output"]["results"][0]["ref"] = "ref_search"
        machine = self.saved("machine.json", cli_document(reply))
        hint = "Refs  --json and --markdown give each citation a reference for airk read --ref and airk verify.\n"
        text = self.text(reply)
        COMPARE.check_evidence_text([self.saved("text.txt", text.replace("More  ", hint + "More  ")), machine])
        with self.assertRaisesRegex(ValueError, "Refs"):
            COMPARE.check_evidence_text([self.saved("text.txt", text + hint), machine])

    def test_the_browser_context_must_name_the_printed_publications(self):
        reply = native_search()
        document = cli_document(reply)
        reply["context"]["publications"][0]["revision"] = "airk-r1:Exporter:4"
        with self.assertRaisesRegex(ValueError, "other publications"):
            self.compare(reply, document)
        reply = native_search()
        reply["context"]["scope"] = "folder:Exporter"
        with self.assertRaisesRegex(ValueError, "no scope digest"):
            self.compare(reply)

    def test_a_refusal_another_operation_or_a_lost_page_token_cannot_pass(self):
        reply = native_search()
        with self.assertRaisesRegex(ValueError, "not a successful"):
            self.compare(reply, {"schema": "airk.cli/1", "ok": False, "error": {"code": "scope_required"}})
        with self.assertRaisesRegex(ValueError, "not a successful"):
            self.compare(reply, {"schema": "airk.cli/1", "ok": True, "command": "search", "data": {"results": []},
                                 "error": {"code": "internal"}})
        for data in (None, {}, []):
            with self.subTest(data), self.assertRaisesRegex(ValueError, "has no data"):
                self.compare(reply, {"schema": "airk.cli/1", "ok": True, "command": "search", "data": data})
        with self.assertRaisesRegex(ValueError, "not the requested evidence read"):
            self.compare(reply, operation="read")
        with self.assertRaisesRegex(ValueError, "expected page token"):
            self.compare(native_search(token=None), paged=True)

    def text(self, reply):
        """The text form as the CLI writes it, independently of the check."""
        if reply["result"]["op"] == "read":
            return ("folder:Exporter   1 folder   Coverage complete\n\n"
                    "src/0.rs  lines 9 to 11 of 40\n 9  fn payout_0() {\n10  \n11  }\n")
        return ("group:Payments   2 folders   Index current   Coverage complete\n"
                "\n  1  Exporter:src/0.rs  line 4  [code, definition]\n     fn payout_0() {\n"
                "\n  2  Specs:src/1.rs  lines 4 to 5  [code, definition]\n     fn payout_1() {\n"
                "\nTotal 5\n\nMore  airk search payout --in Payments --continuation p_01\n")

    def test_the_text_form_shows_every_result_in_order(self):
        for reply in (native_search(folders=2), native_code()):
            machine = self.saved("machine.json", cli_document(reply))
            text = self.text(reply)
            COMPARE.check_evidence_text([self.saved("text.txt", text), machine])
            lines = [line for line in text.splitlines() if line.strip()]
            for removed in range(len(lines)):
                if lines[removed].strip() == "10":
                    continue
                shorter = "\n".join(lines[:removed] + lines[removed + 1:])
                with self.subTest(lines[removed]), self.assertRaises(ValueError):
                    COMPARE.check_evidence_text([self.saved("text.txt", shorter), machine])

    def test_only_the_row_of_a_changed_file_may_say_so(self):
        reply = native_search(folders=2)
        changed = self.text(reply).replace("src/0.rs  line 4  [code, definition]", "src/0.rs  line 4  [code, definition]  source changed")
        saved = self.saved("text.txt", changed)
        with self.assertRaisesRegex(ValueError, "leaves out"):
            COMPARE.check_evidence_text([saved, self.saved("machine.json", cli_document(reply))])
        reply["result"]["output"]["verification"][1]["check"] = "mismatch"
        with self.assertRaisesRegex(ValueError, "leaves out"):
            COMPARE.check_evidence_text([saved, self.saved("machine.json", cli_document(reply))])
        reply["result"]["output"]["verification"][0]["check"] = "mismatch"
        COMPARE.check_evidence_text([saved, self.saved("machine.json", cli_document(reply))])

    def test_the_text_form_must_keep_the_reply_order_and_report_an_empty_result(self):
        machine = self.saved("machine.json", cli_document(native_search(folders=2)))
        blocks = self.text(native_search(folders=2)).split("\n\n")
        swapped = "\n\n".join([blocks[0], blocks[2], blocks[1], *blocks[3:]])
        with self.assertRaisesRegex(ValueError, "repeats or reorders"):
            COMPARE.check_evidence_text([self.saved("text.txt", swapped), machine])
        for reply in (native_search(folders=2), native_code()):
            machine = self.saved("machine.json", cli_document(reply))
            lines = self.text(reply).splitlines()
            invented = "\n  3  Specs:src/9.rs  line 1  [code, text]\n     fn invented() {"
            for position in range(1, len(lines) + 1):
                for extra in (invented, *([lines[position - 1]] if position > 1 and lines[position - 1].strip() else [])):
                    longer = "\n".join([*lines[:position], extra, *lines[position:]])
                    with self.subTest(after=lines[position - 1], extra=extra), self.assertRaises(ValueError):
                        COMPARE.check_evidence_text([self.saved("text.txt", longer), machine])
        empty = self.saved("empty.json", cli_document(native_search(rows=0, token=None)))
        header = "folder:Exporter   1 folder   Coverage complete\n"
        COMPARE.check_evidence_text([self.saved("text.txt", header + "\nNo results.\n\nTotal 0\n"), empty])
        with self.assertRaisesRegex(ValueError, "Total 0"):
            COMPARE.check_evidence_text([self.saved("text.txt", header + "\nNo results.\n\nTotal 2\n"), empty])
        with self.assertRaisesRegex(ValueError, "No results"):
            COMPARE.check_evidence_text([self.saved("text.txt", header), empty])


if __name__ == "__main__":
    unittest.main()
