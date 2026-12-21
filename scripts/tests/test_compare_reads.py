# SPDX-License-Identifier: Apache-2.0
"""Comparison controls for the installed suite's retained read envelopes."""
import importlib.util
import json
from pathlib import Path
import sys
import tempfile
import unittest

SCRIPTS = Path(__file__).parents[1]
sys.path.insert(0, str(SCRIPTS))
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


class UpgradeComparisonTests(unittest.TestCase):
    def run_comparison(self, comparator, before, after):
        with tempfile.TemporaryDirectory() as directory:
            paths = [Path(directory) / name for name in ("before.json", "after.json")]
            for path, value in zip(paths, (before, after)):
                path.write_text(json.dumps(value), encoding="utf-8")
            comparator([str(path) for path in paths])

    def run_same(self, before, after):
        self.run_comparison(COMPARE.check_same, before, after)

    def test_scored_upgrade_accepts_profile_and_numeric_changes_but_checks_order(self):
        def scored(profile, scores):
            value = envelope("a" * 64, "1" * 64)
            value["_meta"] = {COMPARE.SCORING_META: {
                "state": "scored", "ordinary_count": 3, "profile_sha256": profile,
                "scored": [{"ordinary_rank": rank, "score": score} for rank, score in scores],
            }}
            return value

        before = scored("e" * 64, [(1, 0.8), (3, 0.7)])
        self.run_same(before, scored("f" * 64, [(1, 0.9), (3, 0.4)]))
        with self.assertRaisesRegex(ValueError, "ordinary_rank"):
            self.run_same(before, scored("f" * 64, [(3, 0.9), (1, 0.4)]))
        with self.assertRaisesRegex(ValueError, "Invalid read-owner digest"):
            self.run_same(before, scored("invalid", [(1, 0.9), (3, 0.4)]))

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
        "result": {"op": "search", "output": {"results": results, "total": {"kind": "exact", "count": 5}}},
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
        COMPARE.check_evidence_text([self.saved("text.txt", header + "\nNo results.\n"), empty])
        with self.assertRaisesRegex(ValueError, "No results"):
            COMPARE.check_evidence_text([self.saved("text.txt", header), empty])


def plane_read(owner, identity, fingerprint, *, read_scope=None, index="idx_fictional", hits=None):
    """One fictional search read as a transport delivers it under its owner plane."""
    selection = {"owner": owner, "scope_identity": identity, "catalog_revision": 49}
    body = {
        "scope_observation": {
            "schema": 1, "qualifier": "selected_subset", "fingerprint": fingerprint, "selection": dict(selection),
            "members": [{"index_id": index, "memberships": [{"membership_revision": 1, "project_id": "prj_fictional"}],
                         "policy_digest": None, "policy_epoch": 0, "source_revision": 2,
                         "source_root_ids": ["src_fictional"]}],
        },
        "hits": hits or [{"path": "a.rs", "line": 3}],
    }
    if read_scope is not None:
        body["read_scope"] = read_scope
    return {"content": [{"type": "text", "text": json.dumps(body)}], "isError": False, "structuredContent": body,
            "_meta": {COMPARE.SCORING_META: {"state": "scored", "scope": dict(selection)}}}


class PlaneParityTests(unittest.TestCase):
    """5.10: the same read through the open agent route and the Admin I3 route."""

    def agent(self, **changes):
        options = {"read_scope": {"index_ids": ["idx_fictional"], "source": "named"}}
        options.update(changes)
        return plane_read("agent", "7" * 64, "0" * 64, **options)

    def test_owner_plane_identities_and_open_route_read_scope_are_neutral(self):
        self.assertEqual(COMPARE.plane_neutral(self.agent()),
                         COMPARE.plane_neutral(plane_read("admin", "c" * 64, "e" * 64)))

    def test_members_and_results_stay_exact(self):
        admin = COMPARE.plane_neutral(plane_read("admin", "c" * 64, "e" * 64))
        self.assertNotEqual(COMPARE.plane_neutral(self.agent(hits=[{"path": "b.rs", "line": 3}])), admin)
        self.assertNotEqual(COMPARE.plane_neutral(plane_read("admin", "c" * 64, "e" * 64, index="idx_other")),
                            COMPARE.plane_neutral(self.agent()))

    def test_read_scope_must_name_the_read_members(self):
        with self.assertRaisesRegex(ValueError, "read_scope does not name"):
            COMPARE.plane_neutral(self.agent(read_scope={"index_ids": ["idx_other"], "source": "named"}))

    def test_unknown_plane_and_digest_shapes_are_refused(self):
        with self.assertRaisesRegex(ValueError, "unknown read owner plane"):
            COMPARE.plane_neutral(plane_read("browser", "c" * 64, "e" * 64))
        with self.assertRaisesRegex(ValueError, "Invalid read-owner digest"):
            COMPARE.plane_neutral(plane_read("admin", "c" * 64, "not-a-digest"))

    def test_scoring_disclosure_must_repeat_the_read_selection(self):
        read = plane_read("admin", "c" * 64, "e" * 64)
        read["_meta"][COMPARE.SCORING_META]["scope"]["scope_identity"] = "d" * 64
        with self.assertRaisesRegex(ValueError, "different selection"):
            COMPARE.plane_neutral(read)


class RouteTests(unittest.TestCase):
    """4.8: the CLI and I3 answer alike, and loopback MCP refuses evidence."""

    @staticmethod
    def find(*paths, schema="airk.agent.find/2"):
        body = {"schema": schema, "context": {"publications": [{"index_id": "idx_fictional"}]},
                "result": {"op": "search", "output": {"results": [{"path": path} for path in paths]}}}
        return {"content": [{"type": "text", "text": json.dumps(body)}], "structuredContent": body}

    BODY = {"error": {"code": "scoped_read_unavailable",
                      "message": "Open read refused: scoped_read_unavailable."}}
    REFUSED = {"content": [{"type": "text", "text": json.dumps(BODY)}],
               "structuredContent": BODY, "isError": True}

    def test_matching_reads_and_the_loopback_refusal_pass(self):
        COMPARE.check_routes(self.find("a.rs"), self.find("a.rs"), self.REFUSED)

    def test_a_difference_an_empty_read_or_a_public_answer_fails(self):
        read = self.find("a.rs")
        for replies in ((read, self.find("b.rs"), self.REFUSED), (self.find(), self.find(), self.REFUSED),
                        (self.find("a.rs", schema="other"), self.find("a.rs", schema="other"), self.REFUSED),
                        (self.REFUSED, self.REFUSED, self.REFUSED), (read, read, read)):
            with self.subTest(replies=replies), self.assertRaises(ValueError):
                COMPARE.check_routes(*replies)

    def test_only_the_whole_fixed_refusal_is_a_loopback_refusal(self):
        read = self.find("a.rs")
        def text(body):
            return {**self.REFUSED, "content": [{"type": "text", "text": json.dumps(body)}]}
        def both(error):
            body = {"error": {**self.BODY["error"], **error}}
            return {**text(body), "structuredContent": body}
        evidence = read["structuredContent"]
        cases = {
            "evidence in the text": text(evidence),
            "evidence in the structured body": {**self.REFUSED, "structuredContent": evidence},
            "no structured body": {key: value for key, value in self.REFUSED.items() if key != "structuredContent"},
            "another code": both({"code": "scope_name_unknown"}),
            "another message": both({"message": "The folder Payments is withheld."}),
            "a context": both({"context": evidence["context"]}),
            "details": both({"details": {"names": ["folder:Payments"]}}),
            "rows beside the error": {**text({**self.BODY, "hits": []}), "structuredContent": {**self.BODY, "hits": []}},
            "a second block": {**self.REFUSED, "content": self.REFUSED["content"] * 2},
            "metadata": {**self.REFUSED, "_meta": {"scope": "Payments"}},
            "success": {**self.REFUSED, "isError": False},
            "no text": {**self.REFUSED, "content": []},
        }
        for name, reply in cases.items():
            with self.subTest(name), self.assertRaisesRegex(ValueError, "fixed refusal"):
                COMPARE.check_routes(read, read, reply)


def combined_search(owner, *, scored=False, cursor="keep-this-position"):
    identity = ("c" if owner == "admin" else "e") * 64
    selection = {"owner": owner, "scope_identity": identity, "catalog_revision": 49}
    index = "idx_fictional"
    hits = [{"citation": {"path": path, "start_line": 1, "end_line": 2, "content_hash": "8" * 64}}
            for path in ("first.py", "second.py")]
    body = {
        "schema": "airk.combined-read/1",
        "cursor": cursor,
        "selection": {"selection": selection, "identity": identity},
        "publication_vector": {"authority": identity, "members": [{
            "index_id": index, "publication": {"token": "fictional-publication"}}]},
        "members": [{"index_id": index, "result": {
            "hits": hits, "scope_observation": {"schema": 1, "selection": selection,
                                               "members": [{"index_id": index}], "fingerprint": identity}}}],
        "ranking": [{"result_pointer": f"/members/0/result/hits/{position}",
                     "origin": {"publication_ref": {"member": 0}}} for position in range(2)],
    }
    reply = {"content": [{"type": "text", "text": json.dumps(body)}], "isError": False, "structuredContent": body}
    if scored:
        reply["_meta"] = {COMPARE.SCORING_META: {"state": "scored", "scope": dict(selection),
                          "ordinary_count": 2, "scored": [{"ordinary_rank": 2, "score": 0.9},
                                                           {"ordinary_rank": 1, "score": 0.4}]}}
    return reply


class WorkbenchSearchComparisonTests(unittest.TestCase):
    def test_human_reranking_preserves_complete_ordinary_agent_result(self):
        agent = combined_search("agent")
        browser = combined_search("admin", scored=True)
        self.assertNotEqual(COMPARE.search_citations(agent), COMPARE.search_citations(browser))
        self.assertEqual(COMPARE.workbench_search_copy(agent, "agent"),
                         COMPARE.workbench_search_copy(browser, "admin"))
        self.assertNotEqual(COMPARE.workbench_search_copy(agent, "agent"),
                            COMPARE.workbench_search_copy(combined_search("admin", cursor="other-position"), "admin"))

    def test_scoring_must_describe_the_exact_browser_selection_and_ranks(self):
        with self.assertRaisesRegex(ValueError, "returned human scoring"):
            COMPARE.workbench_search_copy(combined_search("agent", scored=True), "agent")
        browser = combined_search("admin", scored=True)
        annotation = browser["_meta"][COMPARE.SCORING_META]
        annotation["scored"][0]["ordinary_rank"] = 3
        with self.assertRaisesRegex(ValueError, "retained ordinary ranks"):
            COMPARE.workbench_search_copy(browser, "admin")
        annotation["scope"]["catalog_revision"] += 1
        with self.assertRaisesRegex(ValueError, "different search selection"):
            COMPARE.workbench_search_copy(browser, "admin")


if __name__ == "__main__":
    unittest.main()
