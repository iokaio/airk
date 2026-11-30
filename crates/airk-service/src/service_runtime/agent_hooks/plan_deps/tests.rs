// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::agent_assist::hook::line_sha256;
use serde_json::json;
use std::sync::atomic::AtomicBool;

const DOC: &str = "docs/plan.md";
const CODE: Style = Style { wiki: false, prefix: true, max_bytes: 8192 };

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn worktree(doc: &str) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    put(root.path(), DOC, doc);
    root
}

fn whole(text: &str) -> Observation {
    Observation {
        path: DOC.into(),
        first_line: Some(1),
        last_line: Some(text.lines().count() as u32),
        line_sha256: text.lines().map(line_sha256).collect(),
    }
}

fn plan_of(root: &Path, text: &str) -> Option<Plan> {
    plan(root, &[whole(text)], &AtomicBool::new(false))
}

fn candidates(docs: &[(&str, &[&str])]) -> Candidates {
    Candidates {
        docs: docs.iter().map(|(id, paths)| ((*id).to_owned(), paths.iter().map(|p| (*p).to_owned()).collect())).collect(),
    }
}

fn deliver(root: &Path, plan: &Plan, found: &Candidates) -> Option<String> {
    let searched = plan.unresolved.clone();
    finish(root, CODE, plan, found, &searched, &AtomicBool::new(false)).map(|fact| fact.text().to_owned())
}

fn review(text: &str) -> Option<String> {
    let tree = worktree(text);
    let plan = plan_of(tree.path(), text)?;
    deliver(tree.path(), &plan, &Candidates::default())
}

#[test]
fn an_open_prerequisite_without_a_condition_is_reported_and_the_order_is_kept() {
    let text = "# Plan\n\n- [ ] P2: Wire the importer. Depends on P1.\n- [ ] P1: Build the schema.\n";
    let got = review(text).unwrap();
    assert!(got.contains("dependent items: 1; documents consulted: 0"), "{got}");
    assert!(got.contains("P1") && got.contains("is not marked complete (cue depends on"), "{got}");
    assert!(got.contains("no observable completion condition stated for"), "{got}");
    assert!(got.contains("`docs/plan.md:3`") && got.contains("`docs/plan.md:4`"), "{got}");
    assert!(got.contains("does not reorder the plan or estimate a duration"), "{got}");
}

#[test]
fn a_complete_prerequisite_with_a_verification_beside_a_name_leaves_nothing_to_report() {
    let text = "# Plan\n\n- [ ] P2: Wire the importer. Depends on P1.\n- [x] P1: Schema; `schema_check` passes.\n";
    assert_eq!(review(text), None);
}

#[test]
fn a_negated_or_quoted_dependency_is_refused() {
    for line in [
        "- P2: Wire it. Does not depend on P1.",
        "- P2: Wire it. This no longer requires P1.",
        "- P2: Wire it. The note \"depends on P1\" is stale.",
        "- P2: Wire it. Never blocked by P1.",
    ] {
        let text = format!("# Plan\n\n{line}\n- [x] P1: Schema.\n");
        let tree = worktree(&text);
        assert!(plan_of(tree.path(), &text).is_none(), "{line}");
    }
}

#[test]
fn a_negated_status_never_counts_as_complete() {
    for status in ["- P1: Schema. Not accepted yet.", "- P1: Schema. Done is rejected.", "- P1: Schema - not complete."] {
        let text = format!("# Plan\n\n- P2: Wire it. Depends on P1.\n{status}\n");
        let got = review(&text).unwrap();
        assert!(got.contains("is not marked complete"), "{status}: {got}");
        assert!(!got.contains("is marked complete"), "{status}: {got}");
    }
}

#[test]
fn a_long_table_cell_is_prose_not_a_status() {
    let text = "# Plan\n\n- P2: Wire it. Depends on P1.\n\n| ID | Notes | State |\n| --- | --- | --- |\n| P1 | No test exists for `schema_check` and it is done soon | open |\n";
    let got = review(text).unwrap();
    assert!(got.contains("is not marked complete"), "{got}");
    assert!(got.contains("status open at"), "{got}");
    assert!(got.contains("no observable completion condition stated for"), "{got}");
}

#[test]
fn a_negated_condition_line_states_no_condition() {
    let text = "# Plan\n\n- P2: Wire it. Depends on P1.\n- [x] P1: Schema. No test exists for `schema_check`.\n";
    let got = review(text).unwrap();
    assert!(got.contains("is marked complete"), "{got}");
    assert!(got.contains("no observable completion condition stated for"), "{got}");
}

#[test]
fn a_cue_far_from_any_name_is_not_a_condition() {
    let text = "# Plan\n\n- P2: Wire it. Depends on P1.\n- [x] P1: Schema. All tests pass once the long-running migration finishes later in the quarter after review.\n";
    assert!(review(text).unwrap().contains("no observable completion condition stated for"));
}

#[test]
fn a_prerequisite_defined_in_a_returned_document_is_read_and_a_contradiction_is_ambiguous() {
    let text = "# Plan\n\n- P2: Wire it. Depends on P9.\n";
    let tree = worktree(text);
    put(tree.path(), "docs/a.md", "- [x] P9: Done; `nine_check` passes.\n");
    put(tree.path(), "docs/b.md", "- [ ] P9: Open.\n");
    let plan = plan_of(tree.path(), text).unwrap();
    assert_eq!(plan.unresolved, ["P9"]);

    assert_eq!(deliver(tree.path(), &plan, &candidates(&[("P9", &["docs/a.md"])])), None);
    let one = deliver(tree.path(), &plan, &candidates(&[("P9", &["docs/b.md"])])).unwrap();
    assert!(one.contains("documents consulted: 1") && one.contains("is not marked complete"), "{one}");
    assert!(one.contains("`docs/b.md:1`"), "{one}");
    let both = deliver(tree.path(), &plan, &candidates(&[("P9", &["docs/a.md", "docs/b.md"])])).unwrap();
    assert!(both.contains("defined more than once"), "{both}");
    assert!(!both.contains("is marked complete"), "{both}");
    let none = deliver(tree.path(), &plan, &Candidates::default()).unwrap();
    assert!(none.contains("no definition found"), "{none}");
}

#[test]
fn more_candidates_than_the_read_limit_leave_the_prerequisite_not_established() {
    let text = "# Plan\n\n- P2: Wire it. Depends on P9.\n";
    let tree = worktree(text);
    let names: Vec<String> = (0..MAX_DOCS + 1).map(|n| format!("docs/c{n}.md")).collect();
    for (n, name) in names.iter().enumerate() {
        let body = if n == 0 { "- [x] P9: Done; `nine_check` passes.\n" } else { "- [x] P1: Unrelated.\n" };
        put(tree.path(), name, body);
    }
    let plan = plan_of(tree.path(), text).unwrap();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let got = deliver(tree.path(), &plan, &candidates(&[("P9", &refs)])).unwrap();
    assert!(got.contains("not established"), "{got}");
}

#[test]
fn a_changed_or_deleted_document_makes_the_hook_refuse() {
    let text = "# Plan\n\n- P2: Wire it. Depends on P9.\n";
    let tree = worktree(text);
    put(tree.path(), "docs/a.md", "- [ ] P9: Open.\n");
    let plan = plan_of(tree.path(), text).unwrap();
    let found = candidates(&[("P9", &["docs/a.md"])]);
    assert!(deliver(tree.path(), &plan, &found).is_some());
    std::fs::remove_file(tree.path().join("docs/a.md")).unwrap();
    assert_eq!(deliver(tree.path(), &plan, &found), None);
    put(tree.path(), "docs/a.md", "- [ ] P9: Open.\n");
    put(tree.path(), DOC, "# Plan\n\n- P2: Wire it. Depends on P9.\nedited\n");
    assert_eq!(deliver(tree.path(), &plan, &found), None);
}

#[test]
fn a_credential_shaped_candidate_path_is_refused() {
    let reply = json!({"results": [{"path": "docs/plan.md"}, {"path": "docs/api-secret-token.md"}]});
    assert_eq!(docs_of(&reply, DOC), None);
    let fine = json!({"results": [{"path": "docs/plan.md"}, {"path": "docs/other.md"}, {"path": "docs/other.md"}, {"path": "src/x.rs"}]});
    assert_eq!(docs_of(&fine, DOC), Some(vec!["docs/other.md".to_owned()]));
}

#[test]
fn an_estimate_is_flagged_unless_the_same_line_measures_it() {
    let text = "# Plan\n\n- P2: Wire it. Depends on P1.\n- [ ] P1: Schema.\nEstimated 3 weeks, actual unknown.\nThe schema took 4 days, measured.\nRollout is 2 weeks.\n";
    let got = review(text).unwrap();
    assert!(got.contains("duration stated without comparable evidence: an estimate (`docs/plan.md:5`)"), "{got}");
    assert!(got.contains("`docs/plan.md:7`"), "{got}");
    assert!(!got.contains("`docs/plan.md:6`"), "{got}");
}

#[test]
fn more_than_the_bounded_number_of_ids_or_dependencies_is_refused() {
    let many = "- P2: Wire it. Depends on P1, P3, P4, P5, P6, P7, P8.\n";
    let text = format!("# Plan\n\n{many}");
    let tree = worktree(&text);
    assert!(plan_of(tree.path(), &text).is_none());
    let own = "- P1 P2 P3 P4 P5: Wire it. Depends on P9.\n";
    let text = format!("# Plan\n\n{own}");
    let tree = worktree(&text);
    assert!(plan_of(tree.path(), &text).is_none());
}

#[test]
fn a_cancelled_plan_yields_nothing() {
    let text = "# Plan\n\n- P2: Wire it. Depends on P1.\n- [ ] P1: Schema.\n";
    let tree = worktree(text);
    assert!(plan(tree.path(), &[whole(text)], &AtomicBool::new(true)).is_none());
}

#[test]
fn a_step_number_is_an_identifier_in_any_case() {
    let text = "# Plan\n\n1. step 4 Wire it. Depends on Step 3.\n2. Step 3 Schema.\n";
    let tree = worktree(text);
    let plan = plan_of(tree.path(), text);
    assert!(plan.is_some(), "no plan");
    let got = deliver(tree.path(), &plan.unwrap(), &Candidates::default()).expect("no fact");
    assert!(got.contains("Step 4") && got.contains("Step 3"), "{got}");
}

#[test]
fn only_the_returned_span_carries_dependencies() {
    let text = "# Plan\n\n- P2: Wire it. Depends on P1.\n- [ ] P1: Schema.\n- P3: Later. Depends on P2.\n";
    let tree = worktree(text);
    let mut seen = whole(text);
    seen.last_line = Some(4);
    seen.line_sha256.truncate(4);
    let plan = plan(tree.path(), &[seen], &AtomicBool::new(false)).unwrap();
    let got = deliver(tree.path(), &plan, &Candidates::default()).unwrap();
    assert!(got.contains("dependent items: 1"), "{got}");
    assert!(!got.contains("P3"), "{got}");
}
