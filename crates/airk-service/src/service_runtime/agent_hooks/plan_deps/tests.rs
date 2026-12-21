// SPDX-License-Identifier: Apache-2.0
use super::super::budget::StopToken;
use super::super::search::{decode_reply, fixture as find};
use super::*;
use airk_core::agent_assist::tools::{LimitReached, Live};
use serde_json::json;
use std::sync::atomic::AtomicBool;

const DOC: &str = "docs/plan.md";
const EXTERNAL: &str = "docs/handoff.md";
const HEADER: &str = "| ID | Status | Prerequisites | Completion |\n| --- | --- | --- | --- |\n";
const STYLE: Style = Style {
    wiki: false,
    max_bytes: 8192,
};

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn worktree(text: &str) -> tempfile::TempDir {
    let tree = airk_host::test_support::tempdir().unwrap();
    put(tree.path(), DOC, text);
    tree
}

fn whole(text: &str) -> Observation {
    Observation {
        path: DOC.into(),
        first_line: Some(1),
        last_line: Some(text.lines().count() as u32),
        line_sha256: text.lines().map(line_sha256).collect(),
    }
}

fn plan(root: &Path, text: &str) -> Option<Plan> {
    let stop = AtomicBool::new(false);
    let budget = ScanBudget::new(StopToken::new(&stop, None), DISCOVERY);
    plan_bounded(root, &[whole(text)], &budget)
}

fn finish(root: &Path, plan: &Plan, docs: &Candidates) -> Option<String> {
    let stop = AtomicBool::new(false);
    let budget = ScanBudget::new(StopToken::new(&stop, None), VERIFY);
    finish_bounded(root, plan, docs, STYLE, &budget).map(|fact| fact.into_text())
}

fn review(text: &str) -> Option<String> {
    let root = worktree(text);
    finish(root.path(), &plan(root.path(), text)?, &Candidates::new())
}

#[test]
fn a_fact_cites_the_explicit_status_and_dependency_in_ledger_order() {
    let text = format!(
        "# Plan\n\n{HEADER}| P9 | open | depends on P1 | - |\n| P1 | pending | - | test `schema_check` passes |\n| P2 | open | requires P1 | - |\n"
    );
    let got = review(&text).unwrap();
    assert_eq!(
        got,
        "Prerequisites stated in the read ledger:\n- P9 `docs/plan.md:5` is marked open\n  Prerequisite P1 `docs/plan.md:6` is marked pending. The cited row records a test criterion.\n- P2 `docs/plan.md:7` is marked open\n  Prerequisite P1 `docs/plan.md:6` is marked pending. The cited row records a test criterion."
    );
}

#[test]
fn a_status_source_cannot_be_borrowed_from_another_table_or_heading() {
    let text = format!(
        "# Past migration\n\n{HEADER}| Step 1 | done | - | test `smoke` passes |\n\n# Active migration\n\n{HEADER}| Step 2 | pending | after Step 1 | - |\n"
    );
    assert!(review(&text).is_none());
    let text = format!(
        "# Active migration\n\n## Step 1 complete\n\n{HEADER}| Step 2 | pending | after Step 1 | - |\n"
    );
    assert!(review(&text).is_none());
    let text = format!(
        "# Active\n\n{HEADER}| P1 | done | - | - |\n| P1 | pending | - | - |\n| P2 | pending | after P1 | - |\n"
    );
    assert!(review(&text).is_none());
}

#[test]
fn prose_conflicts_checklists_and_alternative_dependencies_cannot_certify_status() {
    for cell in [
        "last completed run",
        "done, review not complete",
        "pending. tests still required",
        "[x]",
    ] {
        let text =
            format!("# Plan\n\n{HEADER}| P2 | open | after P1 | - |\n| P1 | {cell} | - | - |\n");
        assert!(review(&text).is_none(), "{cell}");
    }
    let old = "# Plan\n\n- [x] P1: reviewer approval not complete.\n- P2: runs after P1.\n";
    assert!(review(old).is_none());
    for dep in [
        "after P1 or P2",
        "after P1 if enabled",
        "does not depend on P1",
        "\"requires P1\"",
    ] {
        let text = format!(
            "# Plan\n\n{HEADER}| P3 | open | {dep} | - |\n| P1 | pending | - | - |\n| P2 | done | - | - |\n"
        );
        assert!(review(&text).is_none(), "{dep}");
    }
}

#[test]
fn unrelated_test_words_and_mixed_durations_do_not_become_evidence() {
    let text = format!(
        "# Plan\n\n{HEADER}| P2 | open | after P1 | - |\n| P1 | done | - | Notes in logs/run.md; test history follows. |\n\nDone after two reviewers sign. Previous run took 2 hours; reserve 3 days.\n"
    );
    let fact = review(&text).unwrap();
    assert!(fact.contains("P1 `docs/plan.md:6` is marked complete"));
    for unsupported in [
        "criterion",
        "no observable",
        "hours",
        "days",
        "duration",
        "logs/run.md",
    ] {
        assert!(!fact.contains(unsupported), "{fact}");
    }
}

fn result(path: &str) -> serde_json::Value {
    find::hit(path, 5, "text", "documents", None, "matched")
}

fn reply(id: &str, hits: Vec<serde_json::Value>) -> FindReply {
    let total = hits.len();
    let mut body = find::body(hits, total, Vec::new());
    body["request_id"] = json!("synthetic-request");
    body["read_scope"] = json!("current");
    body["scope_observation"] = json!({});
    decode_reply(body, id).unwrap()
}

#[test]
fn incomplete_index_envelopes_refuse_before_resolving_paths() {
    let id = "P1";
    let good = reply(id, vec![result(EXTERNAL)]);
    let stop = AtomicBool::new(false);
    let budget = ScanBudget::new(StopToken::new(&stop, None), DISCOVERY);
    assert_eq!(
        docs_of(good.clone(), id, &budget),
        Some(BTreeSet::from([EXTERNAL.to_owned()]))
    );
    let changes: [(&str, find::Change); 7] = [
        ("outcome", |reply| reply.outcome = Outcome::NotIndexed),
        ("limit", |reply| {
            reply.limit_reached = Some(LimitReached::Time)
        }),
        ("dropped", |reply| reply.dropped = 1),
        ("total 0", |reply| reply.total = 0),
        ("total 2", |reply| reply.total = 2),
        ("live", |reply| reply.results[0].live = Live::Moved),
        ("query", |reply| reply.query = "P9".into()),
    ];
    for (name, change) in changes {
        let mut partial = good.clone();
        change(&mut partial);
        assert!(docs_of(partial, id, &budget).is_none(), "{name}");
    }
    assert!(
        docs_of(
            reply(id, vec![result("docs/api_key_handoff.md")]),
            id,
            &budget
        )
        .is_none()
    );
    let full = reply(id, vec![result(EXTERNAL); SEARCH_LIMIT]);
    assert!(docs_of(full, id, &budget).is_none());
}

#[test]
fn only_the_explicitly_linked_and_confirmed_external_row_can_answer() {
    let text = format!("# Plan\n\n{HEADER}| P2 | open | after [P1](handoff.md) | - |\n");
    let folder = worktree(&text);
    let plan = plan(folder.path(), &text).unwrap();
    let pending =
        format!("# Handoff\n\n{HEADER}| P1 | pending | - | test `handoff_check` passes |\n");
    let unrelated = format!("# Other\n\n{HEADER}| P1 | done | - | test `other_check` passes |\n");
    put(folder.path(), EXTERNAL, &pending);
    put(folder.path(), "docs/other.md", &unrelated);
    let mut candidates =
        Candidates::from([("P1".into(), BTreeSet::from(["docs/other.md".into()]))]);
    assert!(finish(folder.path(), &plan, &candidates).is_none());
    candidates.get_mut("P1").unwrap().insert(EXTERNAL.into());
    let got = finish(folder.path(), &plan, &candidates).unwrap();
    assert!(
        got.contains("P1 `docs/handoff.md:5` is marked pending"),
        "{got}"
    );
    assert!(!got.contains("docs/other.md"));
    put(folder.path(), EXTERNAL, &format!("{pending}\n{unrelated}"));
    assert!(finish(folder.path(), &plan, &candidates).is_none());
    std::fs::remove_file(folder.path().join(EXTERNAL)).unwrap();
    assert!(finish(folder.path(), &plan, &candidates).is_none());
}

#[test]
fn inert_or_uncertain_markup_cannot_supply_a_ledger() {
    let ledger = format!("{HEADER}| P2 | open | after P1 | - |\n| P1 | pending | - | - |\n");
    for text in [
        format!("<!--\n{ledger}-->\n"),
        format!("````md\n```\n{ledger}````\n"),
        format!("```md\n    ```\n{ledger}```\n"),
        format!("<div aria-hidden=true>\n{ledger}</div>\n"),
        format!("---\n{ledger}---\n"),
        format!("+++\n{ledger}+++\n"),
        ledger.lines().map(|line| format!("    {line}\n")).collect(),
        ledger.lines().map(|line| format!("> {line}\n")).collect(),
    ] {
        assert!(review(&text).is_none(), "{text}");
    }
}

#[test]
fn text_hidden_on_a_live_ledger_line_cannot_supply_a_status() {
    let text = format!("{HEADER}| P2 | open | after P1 | - |\n| P1 | <!-- pending --> | - | - |\n");
    assert!(review(&text).is_none());
}

#[test]
fn bounds_and_cancellation_refuse_dense_rows_and_long_lines() {
    let repeated = "after P1, ".repeat(600);
    let body = format!("{HEADER}| P2 | open | {repeated}P1 | - |\n| P1 | pending | - | - |\n");
    assert!(review(&body).is_none());
    let dense = format!("{HEADER}| P9 | open | after P1, P2, P3, P4, P5, P6, P7 | - |\n");
    assert!(review(&dense).is_none());
    let text = format!("{HEADER}| P2 | open | after P1 | - |\n| P1 | pending | - | - |\n");
    let folder = worktree(&text);
    let stop = AtomicBool::new(true);
    let budget = ScanBudget::new(StopToken::new(&stop, None), DISCOVERY);
    assert!(plan_bounded(folder.path(), &[whole(&text)], &budget).is_none());
    let stop = AtomicBool::new(false);
    let tiny = ScanLimits {
        matches: 3,
        ..DISCOVERY
    };
    let budget = ScanBudget::new(StopToken::new(&stop, None), tiny);
    assert!(plan_bounded(folder.path(), &[whole(&text)], &budget).is_none());
}

#[test]
fn stale_plan_or_unobserved_dependent_row_refuse() {
    let text = format!("{HEADER}| P2 | open | after P1 | - |\n| P1 | pending | - | - |\n");
    let folder = worktree(&text);
    let plan = plan(folder.path(), &text).unwrap();
    put(folder.path(), DOC, &format!("{text}\nchanged\n"));
    assert!(finish(folder.path(), &plan, &Candidates::new()).is_none());
    put(folder.path(), DOC, &text);
    let stop = AtomicBool::new(false);
    let budget = ScanBudget::new(StopToken::new(&stop, None), DISCOVERY);
    let seen = Observation {
        path: DOC.into(),
        first_line: Some(4),
        last_line: Some(4),
        line_sha256: vec![line_sha256("| P1 | pending | - | - |")],
    };
    assert!(plan_bounded(folder.path(), &[seen], &budget).is_none());
}

#[test]
fn credential_canary_is_omitted_from_an_emitted_fact() {
    let text = format!(
        "{HEADER}| P2 | open | after P1 | - |\n| P1 | pending | - | test `SECRET_CANARY` passes |\n"
    );
    let got = review(&text).unwrap();
    assert!(got.contains("is marked pending"));
    assert!(!got.contains("CANARY") && !got.contains("criterion"));
}
