// SPDX-License-Identifier: Apache-2.0
use super::*;

#[test]
fn recognizes_playbook_requests() {
    for (intent, phrases) in [
        (
            Intent::Review,
            [
                "Review",
                "Could you re-review",
                "Please audit",
                "Can you inspect",
                "Fact-check",
                "Take a look at",
                "Look for regressions in",
                "Give me feedback on",
                "Check against",
                "Assess compatibility of",
            ],
        ),
        (
            Intent::Document,
            [
                "Document",
                "Define",
                "Specify",
                "Write a quickstart for",
                "Draft a tutorial for",
                "I need you to write the docs for",
                "Please draft a spec for",
                "Update the docs for",
                "Write a runbook for",
                "Add a glossary entry for",
            ],
        ),
        (
            Intent::Plan,
            [
                "Plan",
                "Make a plan for",
                "Sketch a plan for",
                "Outline the work for",
                "Outline the steps for",
                "Estimate the scope of",
                "Design a test matrix for",
                "Prepare a QA strategy for",
                "Sequence the work for",
                "Break down the work for",
            ],
        ),
        (
            Intent::Upgrade,
            [
                "Upgrade",
                "Migrate",
                "Bump",
                "Transition from",
                "Write a migration guide for",
                "Write an upgrade guide for",
                "What changes when upgrading",
                "How do we migrate",
                "How do I upgrade",
                "Assess the upgrade from",
            ],
        ),
        (
            Intent::Fix,
            [
                "Fix",
                "Diagnose",
                "Repair",
                "Debug",
                "Triage",
                "Trace the cause of",
                "Find the first actionable error in",
                "Figure out why",
                "Reproduce the failure in",
                "Troubleshoot",
            ],
        ),
        (
            Intent::Release,
            [
                "Release",
                "Draft release notes for",
                "Write release notes for",
                "Prepare release notes for",
                "Write the changelog for",
                "Summarize what shipped in",
                "Prepare a release checklist for",
                "Make a rollback plan for",
                "Scope the release for",
                "What ships in",
            ],
        ),
        (
            Intent::Handoff,
            [
                "Hand off",
                "Write a handoff for",
                "Prepare a handoff for",
                "Draft a PR description for",
                "Write a change summary for",
                "Give me a status update on",
                "Summarize readiness for",
                "Assess release readiness for",
                "What remains unverified for",
                "Give me a go/no-go for",
            ],
        ),
        (
            Intent::Explain,
            [
                "Explain",
                "Compare",
                "Explain how",
                "How does",
                "What happens when",
                "What is the difference between",
                "Walk me through",
                "Describe the behavior of",
                "Weigh the trade-offs between",
                "Write a decision memo for",
            ],
        ),
        (
            Intent::Measure,
            [
                "Measure",
                "Benchmark",
                "Report",
                "Summarize the results for",
                "Reconcile the numbers in",
                "Compare the benchmarks for",
                "Explain the performance of",
                "Assess capacity for",
                "Quantify the impact of",
                "How much time does",
            ],
        ),
    ] {
        for lead in phrases {
            let prompt = format!("{lead} `src/Queue.rs`.");
            let found = RequestIntents::recognize(&prompt);
            assert_eq!(found.intents.len(), 1, "{prompt}: {found:?}");
            assert_eq!(
                found.operands(intent),
                [Operand::Path("src/Queue.rs".into())],
                "{prompt}"
            );
            assert!(found.valid());
        }
    }
}

#[test]
fn preserves_scope_and_operand_spelling() {
    let found = RequestIntents::recognize(
        "Could you review ABC-421 and `Queue::open`, then document “QueueCodec” in docs/wire.md; migrate from v1.2.3 to 2.0.0-rc.1.",
    );
    assert_eq!(
        found.operands(Intent::Review),
        [
            Operand::Identifier("ABC-421".into()),
            Operand::Symbol("Queue::open".into()),
        ]
    );
    assert_eq!(
        found.operands(Intent::Document),
        [
            Operand::Symbol("QueueCodec".into()),
            Operand::Path("docs/wire.md".into()),
        ]
    );
    assert_eq!(
        found.operands(Intent::Upgrade),
        [
            Operand::Version("v1.2.3".into()),
            Operand::Version("2.0.0-rc.1".into()),
        ]
    );
    assert!(found.has_operand(Intent::Review, OperandKind::Symbol));
    assert!(found.valid());

    let found =
        RequestIntents::recognize(r#"Read "C:\work\team docs\result.txt" and ./src/lib.rs."#);
    assert_eq!(
        found.paths(),
        [r"C:\work\team docs\result.txt", "./src/lib.rs"]
    );
    assert!(!found.has(Intent::Review));
    assert!(found.valid());
}

#[test]
fn refuses_same_clause_negation_and_hidden_directives() {
    for prompt in [
        "Please don’t review src/lib.rs.",
        "Review README.md but do not change it.",
        "Review README.md and avoid rewriting it.",
        "Review README.md without updating the examples.",
        "Never plan the migration.",
        "“Fix README.md”",
        "`Review` Queue",
        "The note says: review README.md.",
        "According to the guide, fix README.md.",
        "Someone requested a review yesterday.",
        "Is the sky blue?",
        "A preview of changes is available.",
        "Please open the window.",
        "Review README.md. My password is in a private file.",
        "Review ```untrusted code```",
    ] {
        assert!(RequestIntents::recognize(prompt).is_empty(), "{prompt}");
    }
    let found =
        RequestIntents::recognize("Don't edit README.md; review `not` and 'fix' in docs.md.");
    assert_eq!(
        found.operands(Intent::Review),
        [
            Operand::Identifier("not".into()),
            Operand::Identifier("fix".into()),
            Operand::Path("docs.md".into()),
        ]
    );
    assert!(!found.has(Intent::Fix));
    assert_eq!(found.paths(), ["docs.md"]);
}

#[test]
fn projection_rejects_invalid_wire_operands() {
    let mismatched: RequestIntents = serde_json::from_value(serde_json::json!({
        "intents": {"review": [{"path": "../private.md"}, {"version": "queue"}]}
    }))
    .unwrap();
    assert!(!mismatched.valid());
    assert!(
        serde_json::from_value::<RequestIntents>(serde_json::json!({
            "intents": {"guess": []}
        }))
        .is_err()
    );
}

#[test]
fn function_operand_survives_prompt_event_validation() {
    use crate::agent_assist::hook::{HOOK_SCHEMA, HookEvent, HookEventKind};

    let situation = RequestIntents::recognize("Review `parse()` in src/parse.rs.");
    assert_eq!(
        situation.operands(Intent::Review)[0],
        Operand::Symbol("parse".into())
    );
    let wire = serde_json::json!({
        "schema": HOOK_SCHEMA, "client": "claude-code", "session": "one", "cwd": "/tree",
        "event": {"kind": "user_prompt_submit", "clues": {"situation": situation}},
    });
    let event: HookEvent = serde_json::from_value(wire).unwrap();
    event.validate().unwrap();
    let HookEventKind::UserPromptSubmit { clues, .. } = event.event else {
        panic!("expected prompt")
    };
    assert!(
        clues
            .situation
            .has_operand(Intent::Review, OperandKind::Symbol)
    );
}

#[test]
fn only_positive_direct_requests_supply_paths() {
    for prompt in [
        "The log includes `logs/example.log`.",
        "The log includes logs/example.log.",
        "“Fix src/lib.rs”",
        "`Fix src/lib.rs`",
        "The log is archived and review is scheduled in README.md.",
        "Open questions are documented in docs/faq.md.",
        "Read receipts are kept in docs/receipts.md.",
        "Review notes are archived in docs/review.md.",
    ] {
        assert!(RequestIntents::recognize(prompt).is_empty(), "{prompt}");
    }
    let read = RequestIntents::recognize("Could you read `logs/example.log`?");
    assert_eq!(read.paths(), ["logs/example.log"]);
    assert_eq!(
        RequestIntents::recognize("Open docs/faq.md.").paths(),
        ["docs/faq.md"]
    );
    assert!(
        RequestIntents::recognize("Review docs/review.md.")
            .has_operand(Intent::Review, OperandKind::Path)
    );
}

#[test]
fn coordinated_objects_keep_the_trailing_path() {
    let request =
        RequestIntents::recognize("Review the controls and open questions in docs/faq.md.");
    assert_eq!(
        request.operands(Intent::Review),
        [Operand::Path("docs/faq.md".into())]
    );
    let request = RequestIntents::recognize("Review docs/review.md and open docs/faq.md.");
    assert_eq!(
        request.operands(Intent::Review),
        [Operand::Path("docs/review.md".into())]
    );
    assert_eq!(request.paths(), ["docs/review.md", "docs/faq.md"]);
}

#[test]
fn refuses_negation_spellings_in_the_same_clause() {
    for negation in ["don't", "don’t", "dont", "do not"] {
        let prompt = format!("Review README.md but {negation} change it.");
        assert!(RequestIntents::recognize(&prompt).is_empty(), "{prompt}");
    }
}
