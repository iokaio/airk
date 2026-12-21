// SPDX-License-Identifier: Apache-2.0

use super::{fixture::*, *};
use serde_json::json;

fn decode(body: Value) -> Option<FindReply> {
    decode_reply(body, "sample")
}

fn found() -> Value {
    body(
        vec![hit(
            "docs/example.md",
            2,
            "text",
            "documents",
            None,
            "matched",
        )],
        1,
        Vec::new(),
    )
}

/// The written `find/2` body projects to exactly these hook fields.
#[test]
fn a_find_2_body_projects_its_hits_publication_and_live_checks() {
    let mut body = body(
        vec![
            hit(
                "src/widget.rs",
                12,
                "definition",
                "code",
                Some(("widget", 12, 30)),
                "matched",
            ),
            hit(
                "src/use.rs",
                4,
                "reference",
                "code",
                Some(("caller", 1, 9)),
                "mismatch",
            ),
        ],
        2,
        Vec::new(),
    );
    body["read_scope"] = json!({"index_ids": [INDEX], "source": "named"});
    let reply = decode(body).expect("decodes");
    assert_eq!(
        reply,
        FindReply {
            query: "sample".into(),
            revision: REVISION.into(),
            outcome: Outcome::Found,
            results: vec![
                FindResult {
                    path: "src/widget.rs".into(),
                    line: 12,
                    kind: FindKind::Definition,
                    category: ResultCategory::Code,
                    name: Some("widget".into()),
                    range: Some(LineRange { start: 12, end: 30 }),
                    live: Live::Current,
                },
                FindResult {
                    path: "src/use.rs".into(),
                    line: 4,
                    kind: FindKind::Uses,
                    category: ResultCategory::Code,
                    name: Some("caller".into()),
                    range: Some(LineRange { start: 1, end: 9 }),
                    live: Live::Unchecked,
                },
            ],
            total: 2,
            dropped: 0,
            changed: vec!["src/use.rs".into()],
            limit_reached: None,
        }
    );
}

#[test]
fn another_schema_or_an_unknown_field_is_no_reply() {
    let mut old = found();
    old["schema"] = json!("airk.agent.find/1");
    assert!(decode(old).is_none());
    let mut extra = found();
    extra["extra_evidence"] = json!(true);
    assert!(decode(extra).is_none());
}

#[test]
fn complete_pages_can_be_empty_or_contain_results() {
    for (body, lines) in [
        (body(Vec::new(), 0, Vec::new()), vec![]),
        (found(), vec![2]),
    ] {
        let reply = decode(body).expect("decodes");
        let SearchCompleteness::Complete(proof) = classify(&reply, 2) else {
            panic!("an uncapped reply should certify its page");
        };
        assert_eq!(
            proof
                .reply()
                .results
                .iter()
                .map(|hit| hit.line)
                .collect::<Vec<_>>(),
            lines
        );
    }
}

#[test]
fn incomplete_pages_never_construct_the_proof() {
    let mut more = found();
    more["continuation"] = json!("p_0000");
    let mut at_least = found();
    at_least["result"]["output"]["total"] = json!({"kind": "at_least", "count": 1});
    let mut whole_file = found();
    whole_file["result"]["output"]["results"][0]["hit"] = json!("file");
    let mut unread = found();
    unread["context"]["publications"][0]["revision"] = Value::Null;
    for (body, limit) in [
        (
            body(Vec::new(), 0, vec![json!({"reason": "time_budget"})]),
            2,
        ),
        (
            body(Vec::new(), 0, vec![json!({"reason": "size_budget"})]),
            2,
        ),
        (
            body(Vec::new(), 0, vec![json!({"reason": "restricted"})]),
            2,
        ),
        (body(Vec::new(), 2, Vec::new()), 2),
        (more, 2),
        (at_least, 2),
        (whole_file, 2),
        (unread, 2),
        (found(), 1),
        (found(), 0),
        (body(Vec::new(), 0, Vec::new()), 0),
    ] {
        let reply = decode(body).expect("decodes");
        assert!(matches!(
            classify(&reply, limit),
            SearchCompleteness::Incomplete
        ));
    }
}
