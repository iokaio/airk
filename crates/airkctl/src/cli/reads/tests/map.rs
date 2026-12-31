// SPDX-License-Identifier: Apache-2.0
//! `map`, `verify`, `read --ref` and `read --outline` against scripted native
//! replies. The replies are hand-written wire documents. The expected text is
//! written from read contract section 7, docs/drastically-simplify/cli.md and
//! "Why a result is here" in search-and-locations.md. The tokens come from
//! scripts/dev/read_vectors.py.
use super::native::{
    HASH, PAYMENTS, REVISION, ROOT, ask, context, delivered, one_folder, reference_of, refused,
    scripted, with,
};
use super::*;

/// The reference to `src/csv.rs` lines 87 to 89.
pub(super) const LINE: &str = "ref_AQEBAQEBAQEBAQEBAQEBAQEFBQUFBQUFBQUFBQUFBQUFBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQKc3JjL2Nzdi5ycwBXWQArsIwouqYycA";
/// The reference to cell D18 of `Payments.xlsx`.
const CELL: &str = "ref_AQEBAQEBAQEBAQEBAQEBAQEFBQUFBQUFBQUFBQUFBQUFBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQNUGF5bWVudHMueGxzeAQSB1BheW91dHMBA0QxOHx8lQp0-oXu";

fn at(path: &str) -> Value {
    json!({"index_id": PAYMENTS, "source_root_id": ROOT, "path": path})
}

fn cited(path: &str, location: Value, cells: Option<&str>) -> Value {
    let mut citation = json!({"at": at(path), "revision": REVISION, "content_hash": HASH,
        "location": location});
    if let Some(cells) = cells {
        citation["cells"] = cells.into();
    }
    citation
}

fn lines(path: &str, start: u32, end: u32) -> Value {
    cited(path, json!({"Lines": {"start": start, "end": end}}), None)
}

pub(super) fn answered(op: &str, output: Value) -> Value {
    json!({"status": "evidence_read", "reply": {
        "status": one_folder("current"),
        "result": {"op": op, "output": output},
        "context": context(),
    }})
}

/// The writer, the workbook cell and a consumer that nothing settles.
fn payments() -> Value {
    let symbol = json!({"kind": "symbol", "at": at("src/csv.rs"), "name": "write_payout_row",
        "location": {"Lines": {"start": 80, "end": 99}}});
    let field = json!({"kind": "symbol", "at": at("src/csv.rs"), "name": "settlement_date",
        "location": {"Lines": {"start": 12, "end": 12}}});
    let cell = json!({"WorksheetRow": {"sheet": "Payouts", "row": 18}});
    let part = json!({"kind": "document_part", "at": at("Payments.xlsx"),
        "name": "Settlement date", "location": cell});
    let definition = lines("src/csv.rs", 12, 12);
    let row = |fields: Value| {
        with(
            json!({"condition": null, "ref": null, "target_ref": null, "missing": [],
                "target": {"state": "resolved", "subject": field},
                "target_citations": [definition], "target_ref": reference_of(&definition)}),
            &fields,
        )
    };
    json!({
        "schema": "airk.agent.related/2",
        "targets": [field],
        "relationships": [
            row(json!({"role": "edit_site", "support": "assignment", "basis": "observed",
                "subject": symbol, "relation": "produces",
                "condition": "feature = \"csv\"",
                "rule": {"id": "map.assignment", "version": 1},
                "citations": [lines("src/csv.rs", 87, 89)], "ref": LINE})),
            row(json!({"role": "requirement", "support": "documented_definition",
                "basis": "documented", "subject": part, "relation": "documents",
                "rule": {"id": "map.document", "version": 1},
                "citations": [cited("Payments.xlsx", cell, Some("D18"))], "ref": CELL})),
            row(json!({"role": "compatibility", "support": "missing", "basis": "unknown",
                "subject": symbol, "relation": "produces",
                "target": {"state": "unresolved", "written": "a consumer"},
                "rule": {"id": "map.unproven-consumer", "version": 1},
                "citations": [lines("src/csv.rs", 87, 89)], "ref": LINE,
                "target_citations": [], "target_ref": null,
                "missing": [{"gap": "no_supporting_evidence", "evidence": "consumer",
                    "check": "consumer_check"}]})),
        ],
        "total": {"kind": "exact", "count": 3},
        "missing": [{"gap": "no_supporting_evidence", "evidence": "end_to_end_test",
            "check": "end_to_end_test"}],
        "filtered": {"hidden": 2, "roles": ["test"]},
        "rules": [
            {"id": "map.assignment", "version": 1},
            {"id": "map.document", "version": 1},
            {"id": "map.unproven-consumer", "version": 1},
        ],
        "verification": [
            {"at": at("Payments.xlsx"), "check": "mismatch"},
            {"at": at("src/csv.rs"), "check": "matched"},
        ],
    })
}

/// The same map with every cited file as it was indexed.
pub(super) fn settled() -> Value {
    let mut output = payments();
    output["verification"][0]["check"] = "matched".into();
    output
}

fn map(output: Value, options: &[&str]) -> (u8, String, String) {
    ask(
        &mut scripted([answered("map", output)]),
        &[&["map", "settlement_date"], options].concat(),
    )
}

#[test]
fn a_map_sends_every_option_and_prints_the_native_reply_once() {
    let mut service = scripted([answered("map", payments())]);
    let arguments = "map settlement_date --in folder:Payments --path src --focus consumers --exclude-type tests --sort path --limit 6 --max-bytes 65536 --timeout 30s --json";
    let (code, stdout, stderr) = ask(&mut service, &arguments.split(' ').collect::<Vec<_>>());
    assert_eq!((code, stderr.as_str()), (0, ""));
    assert_eq!(
        envelope(&stdout),
        json!({"schema": "airk.cli/1", "ok": true, "command": "map",
            "data": with(one_folder("current"), &payments())})
    );
    let sent = serde_json::to_value(&service.sent[0]).unwrap();
    assert_eq!(sent["operation"]["op"], "map");
    let input = &sent["operation"]["input"];
    assert_eq!(
        input["subject"],
        json!({"kind": "target", "target": "settlement_date"})
    );
    assert_eq!(input["focus"], "consumers");
    assert_eq!(input["filters"]["exclude_categories"], json!(["tests"]));
    assert_eq!(
        (&input["order"], &input["limit"]),
        (&"path".into(), &6.into())
    );
    assert_eq!(
        sent["limits"],
        json!({"time_ms": 30000, "max_bytes": 65536})
    );

    let mut service = scripted([answered("map", payments())]);
    let (code, _, _) = ask(&mut service, &["map", "--change", "rename the date"]);
    assert_eq!(code, 0);
    let sent = serde_json::to_value(&service.sent[0]).unwrap();
    let input = &sent["operation"]["input"];
    assert_eq!(
        input["subject"],
        json!({"kind": "change", "change": "rename the date"})
    );
    assert_eq!(input["limit"], 4, "a map page holds 4 by default");
}

#[test]
fn map_text_states_role_basis_place_source_state_and_what_is_open() {
    let (code, stdout, stderr) = map(payments(), &[]);
    assert_eq!((code, stderr.as_str()), (0, ""));
    let expected = "\
folder:Payments   1 folder   Index current   Coverage complete
Target   settlement_date at src/csv.rs  line 12

  1  src/csv.rs  lines 87 to 89  [edit site, observed]
     Observed assignment: write_payout_row produces settlement_date
     When feature = \"csv\"
     To src/csv.rs  line 12

  2  Payments.xlsx  sheet Payouts, D18  [requirement, documented]  source changed since indexing
     Documented definition: Settlement date documents settlement_date
     To src/csv.rs  line 12

  3  src/csv.rs  lines 87 to 89  [compatibility, unknown]
     Unknown: write_payout_row produces a consumer
     Open: no consumer beyond this output was found. To settle it, confirm each consumer of the changed output.

Total 3

Note  Open: no test covers the producer and a consumer together. To settle it, feed the producer's output to the consumer in a test.

Note  The filters hid 2 of these: test.

Refs  --json and --markdown give each citation a reference for airk read --ref and airk verify.
";
    assert_eq!(stdout, expected);
}

/// Copied citations carry their references, and a subset says that it is one.
#[test]
fn map_markdown_carries_the_references_and_discloses_a_subset() {
    let (code, stdout, stderr) = map(payments(), &["--markdown", "--select", "2"]);
    assert_eq!((code, stderr.as_str()), (0, ""));
    let expected = format!(
        "### AIRK map

- Scope: `folder:Payments`
- Revisions: `Payments` `{REVISION}`
- Coverage: complete
- Index freshness: current
- Total: 3
- Subset: positions 2 of 3 on this page
- Note: Open: no test covers the producer and a consumer together. To settle it, feed the producer's output to the consumer in a test.
- Note: The filters hid 2 of these: test.

**Position 2.** `Payments.xlsx` sheet `Payouts`, D18; requirement, documented; source changed since indexing (`{CELL}`)

```text
Documented definition: Settlement date documents settlement_date
To src/csv.rs  line 12
Reference of the other end: {}
```
",
        reference_of(&lines("src/csv.rs", 12, 12)).as_str().unwrap()
    );
    assert_eq!(stdout, expected);
    let (code, _, stderr) = map(payments(), &["--markdown", "--select", "4"]);
    assert_eq!(code, 2);
    assert!(
        stderr.contains("--select names position 4, but this page has 3 results."),
        "{stderr}"
    );
}

/// A name, a path and a condition come from the sources. None of them adds a
/// line, opens Markdown or hides a character.
#[test]
fn a_name_from_a_source_cannot_shape_the_page() {
    let mut output = settled();
    let row = &mut output["relationships"][0];
    row["subject"]["name"] = "write\n\nTotal 99".into();
    row["target"]["subject"]["name"] = "date\u{202e}etad".into();
    row["condition"] = "a\nTotal 98".into();
    output["targets"][0]["name"] = "**date**\u{1b}[2J".into();
    let (code, stdout, _) = map(output.clone(), &[]);
    assert_eq!(code, 0);
    for line in [
        "Target   \"**date**\\u{1b}[2J\" at src/csv.rs  line 12",
        "     Observed assignment: \"write\\u{a}\\u{a}Total 99\" produces \"date\\u{202e}etad\"",
        "     When \"a\\u{a}Total 98\"",
        "Total 3",
    ] {
        assert_eq!(
            stdout.lines().filter(|shown| *shown == line).count(),
            1,
            "{stdout}"
        );
    }
    assert_eq!(stdout.matches("\nTotal ").count(), 1, "{stdout}");
    let (code, stdout, _) = map(output, &["--markdown"]);
    assert_eq!(code, 0);
    assert!(!stdout.contains(['\u{1b}', '\u{202e}']), "{stdout}");
    assert_eq!(stdout.matches("\nTotal ").count(), 0, "{stdout}");
}

/// Every end of every relationship must be verified, and a map that is a lower
/// bound or that abstained is not complete.
#[test]
fn a_strict_map_needs_every_cited_source_and_an_exact_total() {
    assert_eq!(map(settled(), &["--strict", "--json"]).0, 0);
    let unstated = |path: &str| {
        let mut output = settled();
        let checks = output["verification"].as_array_mut().unwrap();
        checks.retain(|check| check["at"]["path"] != path);
        output
    };
    let mut partial = settled();
    partial["total"] = json!({"kind": "at_least", "count": 3});
    let mut abstained = settled();
    abstained["relationships"] = json!([]);
    abstained["targets"] = json!([]);
    abstained["total"] = json!({"kind": "unknown"});
    abstained["verification"] = json!([]);
    for (output, need) in [
        (payments(), "verified citations"),
        (unstated("Payments.xlsx"), "verified citations"),
        (unstated("src/csv.rs"), "verified citations"),
        (partial, "complete coverage"),
        (abstained, "complete coverage"),
    ] {
        let (code, stdout, stderr) = map(output.clone(), &["--strict", "--json"]);
        assert_eq!((code, stderr.as_str()), (1, ""));
        let reply = envelope(&stdout);
        assert_eq!(reply["error"]["code"], "strict_unmet");
        assert_eq!(
            reply["error"]["message"],
            format!(
                "--strict needs {need}; this reply does not show it. The permitted results are kept."
            )
        );
        assert_eq!(reply["data"], with(one_folder("current"), &output));
    }
}

#[test]
fn an_empty_map_does_not_read_as_a_safe_change() {
    let mut output = payments();
    for list in ["targets", "relationships", "verification"] {
        output[list] = json!([]);
    }
    output["total"] = json!({"kind": "unknown"});
    output["missing"] = json!([{"gap": "ambiguous", "evidence": "unique_definition",
        "check": "qualify_target"}]);
    output["filtered"] = json!({"hidden": 0, "roles": []});
    let (code, stdout, _) = map(output, &[]);
    assert_eq!(code, 0);
    let expected = "\
folder:Payments   1 folder   Index current   Coverage complete

No results.

Total unknown

Note  Open: AIRK could not establish that there is only one definition or copy (ambiguous). To settle it, name the target by path, path:line or a qualified name.

Note  An empty map does not show that a change is safe.
";
    assert_eq!(stdout, expected);
}

#[test]
fn a_line_past_the_end_names_the_file_and_line_limit() {
    for (path, total_lines, expected_note) in [
        (
            "fees.rs",
            4,
            "Note  Open: The indexed copy of fees.rs has only 4 lines. Choose a line from 1 to 4, or refresh the index if the file changed.",
        ),
        (
            "one.rs",
            1,
            "Note  Open: The indexed copy of one.rs has only 1 line. Choose line 1, or refresh the index if the file changed.",
        ),
        (
            "empty.rs",
            0,
            "Note  Open: The indexed copy of empty.rs has no lines. Choose another file or target, or refresh the index if the file changed.",
        ),
        (
            "odd\nname.rs",
            3,
            "Note  Open: The indexed copy of \"odd\\u{a}name.rs\" has only 3 lines. Choose a line from 1 to 3, or refresh the index if the file changed.",
        ),
    ] {
        let mut output = payments();
        for list in ["targets", "relationships", "verification"] {
            output[list] = json!([]);
        }
        output["total"] = json!({"kind": "unknown"});
        output["missing"] = json!([{
            "gap": "no_supporting_evidence",
            "evidence": "line_out_of_range",
            "check": "choose_valid_line",
            "line_limit": {"path": path, "total_lines": total_lines}
        }]);
        output["filtered"] = json!({"hidden": 0, "roles": []});
        let (code, stdout, stderr) = map(output, &[]);
        assert_eq!((code, stderr.as_str()), (0, ""));
        assert!(
            stdout.lines().any(|line| line == expected_note),
            "expected `{expected_note}` in:\n{stdout}"
        );
    }
}

#[test]
fn missing_test_and_requirement_give_honest_advice_while_unverified_test_says_read_the_test() {
    let mut output = payments();
    output["missing"] = json!([
        {"gap": "no_supporting_evidence", "evidence": "test", "check": "test_assertion"},
        {"gap": "no_supporting_evidence", "evidence": "requirement", "check": "requirement_review"}
    ]);
    let (code, stdout, stderr) = map(output, &[]);
    assert_eq!((code, stderr.as_str()), (0, ""));
    for expected_note in [
        "Note  Open: no test names the target. To settle it, consider adding a test before you change this code.",
        "Note  Open: no document defines or names the target. To settle it, find the document that governs this code, or confirm there is none.",
    ] {
        assert!(
            stdout.lines().any(|line| line == expected_note),
            "expected `{expected_note}` in:\n{stdout}"
        );
    }

    // When a test row exists without a checked assertion, the CLI keeps "read the test".
    let mut with_test = payments();
    with_test["missing"] = json!([
        {"gap": "no_supporting_evidence", "evidence": "assertion", "check": "read_test"}
    ]);
    let (code, stdout, stderr) = map(with_test, &[]);
    assert_eq!((code, stderr.as_str()), (0, ""));
    let expected_read_test = "Note  Open: no assertion bound to the target was read. To settle it, read the test to see what it checks.";
    assert!(
        stdout.lines().any(|line| line == expected_read_test),
        "expected `{expected_read_test}` in:\n{stdout}"
    );
}

#[test]
fn renamed_import_missing_note_and_coverage_gaps_render_plain_text() {
    let mut output = payments();
    let count = output["relationships"].as_array().unwrap().len();
    output["total"] = json!({"kind": "at_least", "count": count});
    output["missing"] = json!([
        {
            "gap": "no_supporting_evidence",
            "evidence": "renamed_import",
            "check": "read_source",
            "renamed_import": { "at": at("use1.py"), "line": 1 }
        }
    ]);
    let (code, stdout, stderr) = map(output.clone(), &[]);
    assert_eq!((code, stderr.as_str()), (0, ""));
    let expected_with_site = "Note  Open: A file imports this name, or may import it, under another name or with a require call. AIRK does not follow those uses. See use1.py, line 1.";
    assert!(
        stdout.lines().any(|line| line == expected_with_site),
        "expected `{expected_with_site}` in:\n{stdout}"
    );

    // C1: When a map spans multiple folders, the note names the folder too.
    let mut multi = answered("map", output.clone());
    multi["reply"]["status"]["members"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "index_id": "idx_22222222222222222222222222222222",
            "name": "Importer",
            "revision": REVISION
        }));
    multi["reply"]["status"]["folders"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "index_id": "idx_22222222222222222222222222222222",
            "describes": "folder",
            "state": "current",
            "checked_unix_ms": 1000
        }));
    let (code, stdout, stderr) = ask(&mut scripted([multi]), &["map", "settlement_date"]);
    assert_eq!((code, stderr.as_str()), (0, ""));
    let expected_multi = "Note  Open: A file imports this name, or may import it, under another name or with a require call. AIRK does not follow those uses. See Payments:use1.py, line 1.";
    assert!(
        stdout.lines().any(|line| line == expected_multi),
        "expected `{expected_multi}` in:\n{stdout}"
    );

    // Old reply without renamed_import site still renders cleanly.
    output["missing"] = json!([
        {"gap": "no_supporting_evidence", "evidence": "renamed_import", "check": "read_source"}
    ]);
    let (code, stdout, stderr) = map(output, &[]);
    assert_eq!((code, stderr.as_str()), (0, ""));
    let expected_legacy = "Note  Open: A file imports this name, or may import it, under another name or with a require call. AIRK does not follow those uses. To settle it, read the cited source.";
    assert!(
        stdout.lines().any(|line| line == expected_legacy),
        "expected `{expected_legacy}` in:\n{stdout}"
    );
}

/// The five outcomes of one reference to a workbook cell.
fn judged(outcome: &str, extra: Value) -> Value {
    with(
        json!({"ref": CELL, "outcome": outcome,
            "cited": {"at": at("Payments.xlsx"), "path": "Payments.xlsx"},
            "content_hash": HASH, "cells": "D18",
            "location": {"WorksheetRow": {"sheet": "Payouts", "row": 18}}}),
        &extra,
    )
}

#[test]
fn verify_names_the_cited_place_and_what_became_of_it() {
    let moved = json!({"moved_to": {"at": at("old/Payments.xlsx"), "path": "old/Payments.xlsx"}});
    for (outcome, extra, words, strict) in [
        (
            "matched",
            json!({}),
            "The file is at its place and has the cited content.",
            0,
        ),
        (
            "moved",
            moved,
            "The file is gone. One file that the index lists with this content still has it. It is at old/Payments.xlsx.",
            1,
        ),
        (
            "changed",
            json!({}),
            "The file is at its place with other content. The whole file is compared, so the change can lie outside the cited passage.",
            1,
        ),
        (
            "missing",
            json!({}),
            "The file is gone, and no file that the index lists with this content still has it.",
            1,
        ),
        (
            "missing",
            json!({"copies": 2}),
            "The file is gone, and 2 files that the index lists with this content still have it.",
            1,
        ),
        (
            "unchecked",
            json!({"cause": "not_indexed"}),
            "Nothing was settled. The index does not hold a file at this place, so none was read.",
            1,
        ),
        (
            "unchecked",
            json!({"cause": "unreadable"}),
            "Nothing was settled. The file could not be read, or not proved to be the one of this folder.",
            1,
        ),
        (
            "unchecked",
            json!({"cause": "search_incomplete"}),
            "Nothing was settled. The file is gone, and the search among the files that the index lists with this content was not complete.",
            1,
        ),
    ] {
        let output = judged(outcome, extra);
        let mut service = scripted([answered("verify", output.clone())]);
        let (code, stdout, stderr) = ask(&mut service, &["verify", CELL]);
        assert_eq!((code, stderr.as_str()), (0, ""), "{outcome}");
        assert_eq!(
            stdout,
            format!(
                "folder:Payments   1 folder   Index current   Coverage complete\n\nPayments.xlsx  sheet Payouts, D18  {outcome}\n     {words}\n"
            )
        );
        let sent = serde_json::to_value(&service.sent[0]).unwrap();
        assert_eq!(
            sent["operation"],
            json!({"op": "verify", "input": {"ref": CELL}})
        );
        let (code, stdout, _) = ask(
            &mut scripted([answered("verify", output.clone())]),
            &["verify", CELL, "--strict", "--json"],
        );
        assert_eq!(code, strict, "{outcome}");
        assert_eq!(
            envelope(&stdout)["data"],
            with(one_folder("current"), &output)
        );
    }
    let (_, stdout, _) = ask(
        &mut scripted([answered("verify", judged("matched", json!({})))]),
        &["verify", CELL, "--markdown"],
    );
    assert!(
        stdout.ends_with(&format!(
            "**Position 1.** `Payments.xlsx` sheet `Payouts`, D18; matched (`{CELL}`)\n\n```text\nThe file is at its place and has the cited content.\n```\n"
        )),
        "{stdout}"
    );
}

/// The search covers what the index lists. When the index may be behind, the
/// answer says what was left out, and only where a search took place.
#[test]
fn a_search_in_an_older_index_says_what_it_did_not_cover() {
    const LEFT_OUT: &str = "Files that changed since the last index run were not searched.";
    let moved = json!({"moved_to": {"at": at("old/Payments.xlsx"), "path": "old/Payments.xlsx"}});
    for (outcome, extra, searched) in [
        ("moved", moved, true),
        ("missing", json!({}), true),
        ("unchecked", json!({"cause": "search_incomplete"}), true),
        ("unchecked", json!({"cause": "not_indexed"}), false),
        ("matched", json!({}), false),
        ("changed", json!({}), false),
    ] {
        for state in ["current", "changes_detected", "unknown"] {
            let mut reply = answered("verify", judged(outcome, extra.clone()));
            reply["reply"]["status"] = one_folder(state);
            for format in [&[][..], &["--markdown"]] {
                let (code, stdout, _) = ask(
                    &mut scripted([reply.clone()]),
                    &[&["verify", CELL], format].concat(),
                );
                assert_eq!(code, 0);
                assert_eq!(
                    stdout.contains(LEFT_OUT),
                    searched && state != "current",
                    "{outcome} {state}: {stdout}"
                );
            }
        }
    }
}

/// "More than one" stands only where the reply shows more than one.
#[test]
fn several_definitions_are_claimed_only_when_they_are_shown() {
    let open = json!([{"gap": "ambiguous", "evidence": "unique_definition",
        "check": "qualify_target"}]);
    let mut one = settled();
    one["missing"] = open.clone();
    let mut two = one.clone();
    let mut other = two["targets"][0].clone();
    other["at"] = at("src/other.rs");
    two["targets"].as_array_mut().unwrap().push(other);
    // Two words of a change, each with a definition of its own.
    let mut apart = two.clone();
    apart["targets"][1]["name"] = "other".into();
    for (output, several) in [(one, false), (two, true), (apart, false)] {
        let (code, stdout, _) = map(output, &[]);
        assert_eq!(code, 0);
        assert_eq!(
            stdout.contains("the name has more than one definition (ambiguous)"),
            several,
            "{stdout}"
        );
        assert_eq!(
            stdout.contains("AIRK could not establish that there is only one definition or copy"),
            !several,
            "{stdout}"
        );
    }
}

#[test]
fn a_read_by_reference_sends_only_the_reference() {
    let mut passage = super::native::code_read("matched");
    passage["lines"] = json!({"start": 87, "end": 89});
    passage["citation"] = lines("src/csv.rs", 87, 89);
    passage["ref"] = LINE.into();
    let mut service = scripted([delivered(passage)]);
    let (code, stdout, _) = ask(&mut service, &["read", "--ref", LINE, "--markdown"]);
    assert_eq!(code, 0);
    assert!(
        stdout.contains(&format!("`src/csv.rs` lines 87 to 89 (`{LINE}`)")),
        "{stdout}"
    );
    let sent = serde_json::to_value(&service.sent[0]).unwrap();
    let input = &sent["operation"]["input"];
    assert_eq!(input["ref"], LINE);
    assert_eq!(
        (&input["path"], &input["folder"]),
        (&Value::Null, &Value::Null)
    );
    for (error, hint) in [
        (
            json!({"code": "reference_changed", "message": "x", "retryable": false}),
            "airk verify <citation>",
        ),
        (
            json!({"code": "reference_not_found", "message": "x", "retryable": false}),
            "Name the folder or group that holds the cited file with --in.",
        ),
    ] {
        let mut service = scripted([refused(error.clone())]);
        let (code, stdout, _) = ask(&mut service, &["read", "--ref", LINE, "--json"]);
        assert_eq!(code, 1, "{error}");
        assert_eq!(envelope(&stdout)["error"]["code"], error["code"]);
        assert_eq!(envelope(&stdout)["error"]["hint"], hint);
    }
}

#[test]
fn an_outline_shows_the_structure_and_continues_as_a_page() {
    let entry = |level: u32, kind: &str, name: &str, citation: Value| json!({"level": level, "kind": kind, "name": name, "citation": citation});
    let mut entries = [
        with(
            entry(0, "impl", "Writer", lines("src/csv.rs", 80, 120)),
            &json!({"ref": reference_of(&lines("src/csv.rs", 80, 120))}),
        ),
        entry(
            1,
            "function",
            "write_payout_row",
            lines("src/csv.rs", 87, 89),
        ),
    ];
    entries[1]["ref"] = LINE.into();
    let output = json!({"kind": "outline", "at": at("src/csv.rs"), "path": "src/csv.rs",
        "language": "rust", "revision": REVISION, "content_hash": HASH, "entries": entries,
        "total": {"kind": "exact", "count": 3}, "verification": "matched"});
    let page = || {
        let mut reply = delivered(output.clone());
        reply["reply"]["continuation"] = "p_2".into();
        reply
    };
    let line = ["read", "src/csv.rs", "--outline"];
    let mut service = scripted([page()]);
    let (code, stdout, _) = ask(&mut service, &line);
    assert_eq!(code, 0);
    let expected = "\
folder:Payments   1 folder   Index current   Coverage complete

src/csv.rs  outline
  Writer  lines 80 to 120  [impl]
    write_payout_row  lines 87 to 89  [function]

Total 3

Refs  --json and --markdown give each citation a reference for airk read --ref and airk verify.

More  airk read src/csv.rs --outline --continue p_2
";
    assert_eq!(stdout, expected);
    assert!(matches!(
        &service.sent[0].operation,
        airk_core::evidence_read::EvidenceOperation::Read(input) if input.outline
    ));
    let (code, stdout, _) = ask(
        &mut scripted([page()]),
        &[&line[..], &["--strict", "--markdown"]].concat(),
    );
    assert_eq!(code, 0, "a further page is not a failure");
    assert!(
        stdout.ends_with(&format!(
            "**Position 2.** `src/csv.rs` lines 87 to 89 (`{LINE}`)\n\n```text\nwrite_payout_row [function, level 1]\n```\n"
        )),
        "{stdout}"
    );
    assert!(stdout.contains("\n- Total: 3\n"), "{stdout}");
    // Every form says that the file no longer matches.
    let mut stale = output.clone();
    stale["verification"] = "mismatch".into();
    for (format, stated) in [
        (
            &[][..],
            "src/csv.rs  outline  source changed since indexing\n",
        ),
        (
            &["--markdown"],
            "`src/csv.rs` lines 87 to 89; source changed since indexing (",
        ),
    ] {
        let (_, stdout, _) = ask(
            &mut scripted([delivered(stale.clone())]),
            &[&line[..], format].concat(),
        );
        assert!(stdout.contains(stated), "{stdout}");
    }
    // An outline without entries is a success that says so.
    let mut bare = output.clone();
    bare["entries"] = json!([]);
    bare["total"]["count"] = 0.into();
    let (code, stdout, _) = ask(&mut scripted([delivered(bare)]), &line);
    assert_eq!(code, 0);
    assert!(
        stdout.ends_with("src/csv.rs  outline\n\nNo results.\n\nTotal 0\n"),
        "{stdout}"
    );
}
