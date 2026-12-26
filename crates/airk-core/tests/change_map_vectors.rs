// SPDX-License-Identifier: Apache-2.0
//! The Map change request and `airk.agent.related/2` against hand-written
//! cases. An accepted case must encode to the hand-written canonical form,
//! and a refused case must not decode at all.

use airk_core::change_map::{
    ChangeMapReply, ChangeMapRequest, MAX_CANDIDATES, MAX_RELATIONSHIPS, RULE_TEST, RULES,
    Relationship, Support,
    forms::{ASSERTIONS, EXPECT_MODULES, EXPECTATIONS, MACRO_CRATES},
};
use airk_core::project_profile::{ClaimBasis, RuleRef};
use anyhow::{Result, ensure};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const EXPORTER: &str = "idx_11111111111111111111111111111111";
const ROOT: &str = "src_33333333333333333333333333333333";
const REVISION: &str = "airk-r1:44444444444444444444444444444444:7:5555555555555555555555555555555555555555555555555555555555555555";
const HASH: &str = "6666666666666666666666666666666666666666666666666666666666666666";

/// The references to `src/csv.rs:6`, `src/model.rs:3` and `src/caller.rs:3`,
/// as `scripts/dev/read_vectors.py` writes them.
const WRITER_REF: &str = "ref_AREREREREREREREREREREREzMzMzMzMzMzMzMzMzMzMzZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmYKc3JjL2Nzdi5ycwAGBgC-61C7he7OIw";
const MODEL_REF: &str = "ref_AREREREREREREREREREREREzMzMzMzMzMzMzMzMzMzMzZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmYMc3JjL21vZGVsLnJzAAMDAAcwdm8I7P0C";
const CALLER_REF: &str = "ref_AREREREREREREREREREREREzMzMzMzMzMzMzMzMzMzMzZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmYNc3JjL2NhbGxlci5ycwADAwDQDiLW-Pr8lQ";

fn encode<T: DeserializeOwned + Serialize>(value: &Value) -> Result<Value> {
    let decoded: T = serde_json::from_str(&value.to_string())?;
    Ok(serde_json::to_value(decoded)?)
}

fn refused<T: DeserializeOwned>(case: &str, value: &Value) -> Result<()> {
    ensure!(
        serde_json::from_str::<T>(&value.to_string()).is_err(),
        "accepted a refused case: {case}"
    );
    Ok(())
}

fn at(path: &str) -> Value {
    json!({"index_id": EXPORTER, "source_root_id": ROOT, "path": path})
}

fn cite(path: &str, start: usize, end: usize) -> Value {
    json!({"at": at(path), "revision": REVISION, "content_hash": HASH, "location": {"Lines": {"start": start, "end": end}}})
}

fn symbol(path: &str, start: usize, end: usize, name: &str) -> Value {
    json!({"kind": "symbol", "at": at(path), "location": {"Lines": {"start": start, "end": end}}, "name": name})
}

/// An observed assignment from the writer to the field it defines.
fn assignment() -> Value {
    json!({
        "role": "edit_site",
        "support": "assignment",
        "basis": "observed",
        "subject": symbol("src/csv.rs", 3, 8, "write_payout_row"),
        "relation": "produces",
        "target": {"state": "resolved", "subject": symbol("src/model.rs", 3, 3, "settlement_date")},
        "condition": "payout.is_manual",
        "rule": {"id": "map.assignment", "version": 1},
        "citations": [cite("src/csv.rs", 6, 6)],
        "ref": WRITER_REF,
        "target_citations": [cite("src/model.rs", 3, 3)],
        "target_ref": MODEL_REF,
        "missing": []
    })
}

fn outside_call() -> Value {
    json!({
        "role": "edit_site",
        "support": "candidate",
        "basis": "inferred",
        "subject": symbol("src/csv.rs", 3, 8, "write_payout_row"),
        "relation": "calls",
        "target": {"state": "outside_selection"},
        "condition": null,
        "rule": {"id": "map.call", "version": 1},
        "citations": [cite("src/csv.rs", 6, 6)],
        "ref": WRITER_REF,
        "target_citations": [],
        "target_ref": null,
        "missing": [{"gap": "outside_selection", "evidence": "target_end", "check": "widen_selection"}]
    })
}

fn unknown_consumer() -> Value {
    json!({
        "role": "compatibility",
        "support": "missing",
        "basis": "unknown",
        "subject": symbol("src/csv.rs", 3, 8, "write_payout_row"),
        "relation": "produces",
        "target": {"state": "unresolved", "written": "settlement_date"},
        "condition": null,
        "rule": {"id": "map.unproven-consumer", "version": 1},
        "citations": [cite("src/csv.rs", 6, 6)],
        "ref": WRITER_REF,
        "target_citations": [],
        "target_ref": null,
        "missing": [{"gap": "no_supporting_evidence", "evidence": "consumer", "check": "consumer_check"}]
    })
}

/// A call whose binding is unproven, naming four admitted candidates.
fn candidate_call() -> Value {
    json!({
        "role": "possible_consumer",
        "support": "candidate",
        "basis": "inferred",
        "subject": symbol("src/caller.rs", 1, 7, "render"),
        "relation": "calls",
        "target": {
            "state": "unresolved",
            "written": "format_date",
            "candidates": [
                symbol("a/dates.rs", 1, 3, "format_date"),
                symbol("b/dates.rs", 1, 3, "format_date"),
                symbol("c/dates.rs", 1, 3, "format_date"),
                symbol("d/dates.rs", 1, 3, "format_date")
            ]
        },
        "condition": null,
        "rule": {"id": "map.call", "version": 1},
        "citations": [cite("src/caller.rs", 3, 3)],
        "ref": CALLER_REF,
        "target_citations": [],
        "target_ref": null,
        "missing": [{"gap": "ambiguous", "evidence": "binding", "check": "read_source"}]
    })
}

/// `value` with another `key`. New citations bring their own reference, so a
/// refused case is refused for what its name says.
fn with(mut value: Value, key: &str, replacement: Value) -> Value {
    let reference = || match replacement[0]["at"]["path"].as_str() {
        Some("src/csv.rs") => json!(WRITER_REF),
        Some("src/model.rs") => json!(MODEL_REF),
        _ => Value::Null,
    };
    match key {
        "citations" => value["ref"] = reference(),
        "target_citations" => value["target_ref"] = reference(),
        _ => {}
    }
    value[key] = replacement;
    value
}

#[test]
fn requests_fill_their_defaults_before_encoding() -> Result<()> {
    let accepted = [
        (
            json!({"subject": {"kind": "target", "target": "settlement_date"}}),
            json!({"subject": {"kind": "target", "target": "settlement_date"}, "focus": null, "filters": {}, "order": "best", "limit": 4}),
        ),
        (
            json!({"subject": {"kind": "change", "change": "Write the bank posting date"}, "focus": "consumers", "filters": {"categories": ["code"]}, "order": "path", "limit": 32}),
            json!({"subject": {"kind": "change", "change": "Write the bank posting date"}, "focus": "consumers", "filters": {"categories": ["code"]}, "order": "path", "limit": 32}),
        ),
        (
            json!({"subject": {"kind": "target", "target": "src/csv.rs:89"}, "focus": null, "limit": 1}),
            json!({"subject": {"kind": "target", "target": "src/csv.rs:89"}, "focus": null, "filters": {}, "order": "best", "limit": 1}),
        ),
    ];
    for (input, expected) in accepted {
        assert_eq!(encode::<ChangeMapRequest>(&input)?, expected, "{input}");
    }

    let long_change = "x".repeat(1_025);
    let refused_cases = [
        (
            "both a target and a change",
            json!({"subject": {"kind": "target", "target": "a", "change": "b"}}),
        ),
        ("no subject", json!({"focus": "tests"})),
        (
            "blank target",
            json!({"subject": {"kind": "target", "target": "  "}}),
        ),
        (
            "NUL in a target",
            json!({"subject": {"kind": "target", "target": "a\u{0}b"}}),
        ),
        (
            "change too long",
            json!({"subject": {"kind": "change", "change": long_change}}),
        ),
        (
            "unknown subject kind",
            json!({"subject": {"kind": "paths", "paths": ["a"]}}),
        ),
        (
            "unknown focus",
            json!({"subject": {"kind": "target", "target": "a"}, "focus": "everything"}),
        ),
        (
            "limit zero",
            json!({"subject": {"kind": "target", "target": "a"}, "limit": 0}),
        ),
        (
            "limit above the page",
            json!({"subject": {"kind": "target", "target": "a"}, "limit": 33}),
        ),
        (
            "a continuation inside the input",
            json!({"subject": {"kind": "target", "target": "a"}, "continuation": "p_01"}),
        ),
    ];
    for (case, value) in refused_cases {
        refused::<ChangeMapRequest>(case, &value)?;
    }
    Ok(())
}

#[test]
fn relationships_show_what_their_basis_requires() -> Result<()> {
    for value in [
        assignment(),
        outside_call(),
        unknown_consumer(),
        candidate_call(),
    ] {
        assert_eq!(encode::<Relationship>(&value)?, value);
    }

    let refused_cases = [
        (
            "basis does not match support",
            with(assignment(), "basis", json!("inferred")),
        ),
        (
            "a source check as an edit site",
            with(assignment(), "support", json!("source_check")),
        ),
        (
            "an observed edge without its own citation",
            with(assignment(), "citations", json!([])),
        ),
        (
            "a resolved target without its citation",
            with(assignment(), "target_citations", json!([])),
        ),
        (
            "a citation in another file than the subject",
            with(
                assignment(),
                "citations",
                json!([cite("src/model.rs", 3, 3)]),
            ),
        ),
        (
            "a candidate with a resolved target",
            with(
                with(
                    with(assignment(), "support", json!("candidate")),
                    "basis",
                    json!("inferred"),
                ),
                "missing",
                json!([{"gap": "ambiguous", "evidence": "unique_definition", "check": "qualify_target"}]),
            ),
        ),
        (
            "an outside target that cites the outside",
            with(
                outside_call(),
                "target_citations",
                json!([cite("src/csv.rs", 6, 6)]),
            ),
        ),
        (
            "an outside target that does not say so",
            with(outside_call(), "missing", json!([])),
        ),
        (
            "an outside target with a name",
            with(
                outside_call(),
                "target",
                json!({"state": "outside_selection", "written": "format_date"}),
            ),
        ),
        (
            "an unknown edge that cites the unproven end",
            with(
                unknown_consumer(),
                "target_citations",
                json!([cite("src/model.rs", 3, 3)]),
            ),
        ),
        (
            "missing evidence reaching outside the selection",
            with(
                with(
                    unknown_consumer(),
                    "target",
                    json!({"state": "outside_selection"}),
                ),
                "missing",
                json!([{"gap": "outside_selection", "evidence": "target_end", "check": "widen_selection"}]),
            ),
        ),
        (
            "an observed edge with an unresolved target",
            with(
                with(
                    assignment(),
                    "target",
                    json!({"state": "unresolved", "written": "settlement_date"}),
                ),
                "missing",
                json!([{"gap": "no_supporting_evidence", "evidence": "binding", "check": "read_source"}]),
            ),
        ),
        ("five candidates", {
            let mut value = candidate_call();
            if let Some(list) = value["target"]["candidates"].as_array_mut() {
                list.push(symbol("e/dates.rs", 1, 3, "format_date"));
            }
            value
        }),
        ("a candidate named twice", {
            let mut value = candidate_call();
            value["target"]["candidates"][1] = symbol("a/dates.rs", 1, 3, "format_date");
            value
        }),
        (
            "a condition not cited where it is written",
            with(
                with(unknown_consumer(), "condition", json!("payout.is_manual")),
                "citations",
                json!([]),
            ),
        ),
        (
            "an unknown edge with nothing missing",
            with(unknown_consumer(), "missing", json!([])),
        ),
        (
            "a reference to another citation",
            with(assignment(), "ref", json!(MODEL_REF)),
        ),
        (
            "a citation without its reference",
            with(assignment(), "target_ref", Value::Null),
        ),
        (
            "a reference without a citation",
            with(unknown_consumer(), "target_ref", json!(MODEL_REF)),
        ),
        (
            "a blank condition",
            with(assignment(), "condition", json!(" ")),
        ),
        ("a missing condition key", {
            let mut value = assignment();
            if let Some(object) = value.as_object_mut() {
                object.remove("condition");
            }
            value
        }),
        (
            "an unknown field",
            with(assignment(), "confidence", json!(0.9)),
        ),
        (
            "a repeated missing entry",
            with(
                unknown_consumer(),
                "missing",
                json!([
                    {"gap": "no_supporting_evidence", "evidence": "consumer", "check": "consumer_check"},
                    {"gap": "no_supporting_evidence", "evidence": "consumer", "check": "consumer_check"}
                ]),
            ),
        ),
    ];
    for (case, value) in refused_cases {
        refused::<Relationship>(case, &value)?;
    }
    Ok(())
}

fn reply() -> Value {
    json!({
        "schema": "airk.agent.related/2",
        "targets": [symbol("src/model.rs", 3, 3, "settlement_date")],
        "relationships": [assignment(), unknown_consumer()],
        "total": {"kind": "exact", "count": 6},
        "missing": [{"gap": "no_supporting_evidence", "evidence": "requirement", "check": "requirement_review"}],
        "filtered": {"hidden": 1, "roles": ["requirement"]},
        "rules": [
            {"id": "map.assignment", "version": 1},
            {"id": "map.order", "version": 1},
            {"id": "map.target", "version": 1},
            {"id": "map.unproven-consumer", "version": 1}
        ],
        "verification": [
            {"at": at("src/csv.rs"), "check": "mismatch"},
            {"at": at("src/model.rs"), "check": "matched"}
        ]
    })
}

#[test]
fn replies_name_their_rules_and_never_claim_more_than_they_hold() -> Result<()> {
    let value = reply();
    assert_eq!(encode::<ChangeMapReply>(&value)?, value);
    let empty = json!({
    "schema": "airk.agent.related/2",
    "targets": [],
    "relationships": [],
    "total": {"kind": "unknown"},
    "missing": [{"gap": "outside_selection", "evidence": "definition", "check": "widen_selection"}],
    "filtered": {"hidden": 0, "roles": []},
        "rules": [{"id": "map.order", "version": 1}, {"id": "map.target", "version": 2}],
        "verification": []
    });
    assert_eq!(encode::<ChangeMapReply>(&empty)?, empty);
    let out_of_range = json!({
        "schema": "airk.agent.related/2",
        "targets": [],
        "relationships": [],
        "total": {"kind": "unknown"},
        "missing": [{
            "gap": "no_supporting_evidence",
            "evidence": "line_out_of_range",
            "check": "choose_valid_line",
            "line_limit": {"path": "fees.rs", "total_lines": 4}
        }],
        "filtered": {"hidden": 0, "roles": []},
        "rules": [{"id": "map.order", "version": 1}, {"id": "map.target", "version": 2}],
        "verification": []
    });
    assert_eq!(encode::<ChangeMapReply>(&out_of_range)?, out_of_range);
    refused::<ChangeMapReply>(
        "line_out_of_range without line_limit",
        &with(
            out_of_range.clone(),
            "missing",
            json!([{"gap": "no_supporting_evidence", "evidence": "line_out_of_range", "check": "choose_valid_line"}]),
        ),
    )?;
    refused::<ChangeMapReply>(
        "line_limit on non-line_out_of_range evidence",
        &with(
            out_of_range.clone(),
            "missing",
            json!([{"gap": "no_supporting_evidence", "evidence": "definition", "check": "qualify_target", "line_limit": {"path": "fees.rs", "total_lines": 4}}]),
        ),
    )?;
    refused::<ChangeMapReply>(
        "line_limit with blank path",
        &with(
            out_of_range.clone(),
            "missing",
            json!([{"gap": "no_supporting_evidence", "evidence": "line_out_of_range", "check": "choose_valid_line", "line_limit": {"path": "   ", "total_lines": 4}}]),
        ),
    )?;
    refused::<ChangeMapReply>(
        "line_limit with oversized path",
        &with(
            out_of_range,
            "missing",
            json!([{"gap": "no_supporting_evidence", "evidence": "line_out_of_range", "check": "choose_valid_line", "line_limit": {"path": "a".repeat(1025), "total_lines": 4}}]),
        ),
    )?;
    refused::<ChangeMapReply>(
        "an abstained map that says nothing",
        &with(empty.clone(), "missing", json!([])),
    )?;
    refused::<ChangeMapReply>(
        "an abstained map with results",
        &with(reply(), "total", json!({"kind": "unknown"})),
    )?;

    let refused_cases = [
        (
            "version 1 schema",
            with(reply(), "schema", json!("airk.agent.related/1")),
        ),
        (
            "rules out of order",
            with(
                reply(),
                "rules",
                json!([
                    {"id": "map.order", "version": 1},
                    {"id": "map.assignment", "version": 1},
                    {"id": "map.target", "version": 1},
                    {"id": "map.unproven-consumer", "version": 1}
                ]),
            ),
        ),
        (
            "a relationship from an unreported rule",
            with(
                reply(),
                "rules",
                json!([{"id": "map.assignment", "version": 1}]),
            ),
        ),
        (
            "a total smaller than the page",
            with(reply(), "total", json!({"kind": "exact", "count": 1})),
        ),
        (
            "hidden results without a role",
            with(reply(), "filtered", json!({"hidden": 2, "roles": []})),
        ),
        (
            "a ReadStatus field",
            with(reply(), "coverage", json!("complete")),
        ),
        (
            "a page above 32",
            with(
                reply(),
                "relationships",
                Value::Array(vec![assignment(); 33]),
            ),
        ),
    ];
    for (case, value) in refused_cases {
        refused::<ChangeMapReply>(case, &value)?;
    }
    Ok(())
}

#[test]
fn every_rule_publishes_its_support() -> Result<()> {
    let mut ids = BTreeSet::new();
    for rule in RULES {
        // Each identity decodes as a claim rule reference.
        let decoded: RuleRef =
            serde_json::from_value(json!({"id": rule.id, "version": rule.version}))?;
        assert_eq!(decoded, rule.rule());
        assert_eq!(
            rule.version_name(),
            format!("airk.{}/{}", rule.id, rule.version)
        );
        for text in [
            rule.input,
            rule.work,
            rule.direction,
            rule.conditions,
            rule.abstains,
        ] {
            ensure!(
                !text.trim().is_empty(),
                "{} has an empty support entry",
                rule.id
            );
        }
        ensure!(ids.insert(rule.id), "{} is published twice", rule.id);
    }
    assert_eq!(
        ids.into_iter().collect::<Vec<_>>(),
        [
            "map.assignment",
            "map.binding",
            "map.call",
            "map.configuration",
            "map.definition",
            "map.document",
            "map.order",
            "map.reader",
            "map.shared-field",
            "map.target",
            "map.test-assertion",
            "map.trace",
            "map.unproven-consumer",
        ]
    );
    assert_eq!(MAX_RELATIONSHIPS, 128);
    assert_eq!(MAX_CANDIDATES, 4);
    // A candidate and a shared field are guesses, a definition in a document
    // is documented, and missing evidence is unknown.
    assert_eq!(Support::Candidate.basis(), ClaimBasis::Inferred);
    assert_eq!(Support::SharedField.basis(), ClaimBasis::Inferred);
    assert_eq!(
        Support::DocumentedDefinition.basis(),
        ClaimBasis::Documented
    );
    assert_eq!(Support::Assignment.basis(), ClaimBasis::Observed);
    assert_eq!(Support::SourceCheck.basis(), ClaimBasis::Observed);
    assert_eq!(Support::Reference.basis(), ClaimBasis::Observed);
    assert_eq!(Support::Missing.basis(), ClaimBasis::Unknown);
    Ok(())
}

/// The contract publishes the support table word for word.
#[test]
fn the_contract_publishes_every_rule() {
    const CONTRACT: &str = include_str!("../src/change_map/CONTRACT.md");
    for rule in RULES {
        let heading = format!("### `{}/{}`\n", rule.id, rule.version);
        let (_, section) = CONTRACT.split_once(&heading).expect(rule.id);
        let section = section.split("\n### ").next().unwrap_or_default();
        for text in [rule.input, rule.work, rule.direction, rule.abstains] {
            assert!(section.contains(text), "{}: {text}", rule.id);
        }
        // The shared text on guards stands once, before the rules.
        assert!(
            section.contains(rule.conditions)
                || section.contains("As in \"Guards\" above.")
                    && CONTRACT.contains(rule.conditions),
            "{}",
            rule.id
        );
    }
}

/// The table names every form of the closed lists, and no other.
#[test]
fn the_test_rule_publishes_every_assertion_form() {
    let mut forms: Vec<&str> = (ASSERTIONS.iter())
        .flat_map(|form| {
            [form.on, form.one, form.two]
                .into_iter()
                .flatten()
                .copied()
                .chain(form.module)
                .chain(
                    form.imported
                        .iter()
                        .map(|(module, _)| module.trim_end_matches('.')),
                )
        })
        .chain(EXPECTATIONS.iter().copied())
        .chain(EXPECT_MODULES.iter().map(|(module, _)| *module))
        // The standard library of Rust is named under its macros.
        .filter(|name| !matches!(*name, "std" | "core"))
        // Written out above the lists, or beside them.
        .chain([
            "expect(value)",
            "read_text()",
            "open(...).read()",
            "__file__",
            "default",
            "strict",
        ])
        .collect();
    let mut published: Vec<&str> = RULE_TEST.input.split('`').skip(1).step_by(2).collect();
    for names in [&mut forms, &mut published] {
        names.sort_unstable();
        names.dedup();
    }
    assert_eq!(published, forms);
    let macros = RULE_TEST.abstains;
    for name in MACRO_CRATES {
        let named = macros.contains(&format!("`{name}`"));
        assert_eq!(named, !matches!(*name, "std" | "core" | "alloc"), "{name}");
    }
}
