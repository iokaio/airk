// SPDX-License-Identifier: Apache-2.0

use super::*;
use airk_core::agent_assist::{
    FileRole,
    tools::{FindKind, FindResult, LimitReached, Live},
};

fn empty_reply() -> FindReply {
    FindReply {
        schema: FIND_SCHEMA.to_owned(),
        query: "sample".to_owned(),
        kind: Some(FindKind::Text),
        revision: "revision-one".to_owned(),
        outcome: Outcome::NothingFound,
        results: vec![],
        total: 0,
        dropped: 0,
        changed: vec![],
        limit_reached: None,
        settings: None,
    }
}

fn found_reply() -> FindReply {
    FindReply {
        outcome: Outcome::Found,
        results: vec![FindResult {
            path: "docs/example.md".to_owned(),
            line: 2,
            kind: FindKind::Text,
            role: FileRole::Document,
            name: None,
            range: None,
            live: Live::Current,
            uses: None,
            first_uses: vec![],
            tests: vec![],
            syntax_kind: None,
            signature: None,
        }],
        total: 1,
        ..empty_reply()
    }
}

#[test]
fn complete_pages_can_be_empty_or_contain_results() {
    for (reply, lines) in [(empty_reply(), vec![]), (found_reply(), vec![2])] {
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
    for (reply, limit) in [
        (
            FindReply {
                outcome: Outcome::NotIndexed,
                ..empty_reply()
            },
            2,
        ),
        (
            FindReply {
                dropped: 1,
                ..found_reply()
            },
            2,
        ),
        (
            FindReply {
                limit_reached: Some(LimitReached::Time),
                ..empty_reply()
            },
            2,
        ),
        (
            FindReply {
                limit_reached: Some(LimitReached::Size),
                ..found_reply()
            },
            2,
        ),
        (
            FindReply {
                total: 2,
                ..found_reply()
            },
            2,
        ),
        (
            FindReply {
                total: 0,
                ..found_reply()
            },
            2,
        ),
        (
            FindReply {
                schema: "unknown".to_owned(),
                ..empty_reply()
            },
            2,
        ),
        (found_reply(), 1),
        (found_reply(), 0),
        (empty_reply(), 0),
    ] {
        assert!(matches!(
            classify(&reply, limit),
            SearchCompleteness::Incomplete
        ));
    }
}
