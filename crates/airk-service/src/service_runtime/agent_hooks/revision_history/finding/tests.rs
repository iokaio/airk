// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::service_runtime::agent_hooks::{budget::StopToken, revision_history::tests::Repo};
use airk_core::agent_assist::{
    hook::{HookClient, PromptDetector, extract_prompt_with_detectors},
    session::{Policy, PromptFinish, PromptUpdate, TaskBoundary, TaskInstall},
};
use serde_json::{Value, json};
use std::{fs, sync::atomic::AtomicBool, time::Duration};

const PATH: &str = "tests/queue.rs";
const WITNESS: &str = "fn check_capacity() { assert_eq!(capacity_state(), 2); }\n";
const WITNESS_SHA: &str = "5814c5f205d747470a275aa92de84967d9b1f30dafda41e40b13969e867d42ce";
const RECEIPT: &str = "review/witness.json";
const CANARY: &str = "github_pat_syntheticcanaryvalue";

fn write(repo: &Repo, path: &str, text: &str) {
    let target = repo.root().join(path);
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(target, text).unwrap();
}

fn observation(witness: &str) -> Observation {
    Observation {
        path: PATH.to_owned(),
        first_line: Some(1),
        last_line: Some(1),
        line_sha256: vec![line_sha256(witness.lines().next().unwrap())],
    }
}

fn case(repo: &Repo, fixed: bool, replace_witness: bool) -> (String, String) {
    write(repo, PATH, WITNESS);
    write(
        repo,
        "src/original.rs",
        "fn capacity_state() -> i32 { 1 }\n",
    );
    repo.git(&["add", "."]);
    let base = repo.commit("prior finding");

    repo.git(&["mv", "src/original.rs", "src/moved.rs"]);
    write(
        repo,
        "src/moved.rs",
        if fixed {
            "fn capacity_state() -> i32 { 2 }\n"
        } else {
            "\n\nfn capacity_state() -> i32 { 1 }\n"
        },
    );
    if replace_witness {
        write(
            repo,
            PATH,
            "fn check_capacity() { assert_eq!(capacity_state(), 1); }\n",
        );
    }
    repo.git(&["add", "."]);
    let head = repo.commit("new revision");
    (base, head)
}

fn receipt(base: &str, head: &str, pass: bool) -> Value {
    json!({
        "witness": PATH,
        "witness_sha256": WITNESS_SHA,
        "prior": {"source_commit": base, "clean": true, "outcome": "failed"},
        "current": {"source_commit": head, "clean": true,
            "outcome": if pass {"passed"} else {"failed"}}
    })
}

fn request(base: &str, head: &str) -> FindingReviewRequest {
    FindingReviewRequest {
        base: base.to_owned(),
        head: head.to_owned(),
        witness: PATH.to_owned(),
        receipt: Some(RECEIPT.to_owned()),
    }
}

fn check(repo: &Repo, request: &FindingReviewRequest, witness: &str) -> Option<VerifiedFact> {
    let cancel = AtomicBool::new(false);
    let cutoff = Instant::now() + Duration::from_secs(30);
    let scan = ScanBudget::new(StopToken::new(&cancel, Some(cutoff)), SCAN);
    prepare(
        repo.root(),
        request,
        &[observation(witness)],
        &scan,
        cutoff,
        Wording {
            max_bytes: 1600,
            ..Wording::default()
        },
    )
}

#[test]
fn the_witness_prefix_counts_toward_the_scan_limit() {
    let mut returned = observation(WITNESS);
    returned.first_line = Some(9);
    returned.last_line = Some(9);
    let live = format!("{}{WITNESS}", "\n".repeat(8));
    let cancel = AtomicBool::new(false);
    let scan = ScanBudget::new(
        StopToken::new(&cancel, None),
        ScanLimits {
            matches: 8,
            bytes: 4096,
        },
    );
    assert!(observed_witness(&live, PATH, &[returned], &scan).is_none());
}

#[test]
fn the_original_witness_can_support_resolution_after_source_moves() {
    let repo = Repo::new();
    let (base, head) = case(&repo, true, false);
    let observed = request(&base, "HEAD");
    let without = check(&repo, &observed, WITNESS).unwrap();
    assert!(without.text().contains("Finding status unknown."));
    write(&repo, RECEIPT, &receipt(&base, &head, true).to_string());
    let fact = check(&repo, &observed, WITNESS).unwrap();
    assert!(fact.text().contains(&format!(
        "Base {base}. Candidate {head} descends from the base."
    )));
    assert!(
        fact.text()
            .contains("Candidate witness at tests/queue.rs:1.")
    );
    assert_eq!(
        fact.text().lines().last(),
        Some(concat!(
            "The receipt at review/witness.json reports that the witness failed at the base and passed at the candidate. ",
            "This reported pass supports resolution under this witness."
        ))
    );
    assert_eq!(fact.root(), repo.root().canonicalize().unwrap());
    assert!(!fact.text().contains("assert_eq!"));
    assert!(!fact.text().contains(WITNESS_SHA));
}

#[test]
fn moving_and_reformatting_source_cannot_close_a_still_failing_witness() {
    let repo = Repo::new();
    let (base, head) = case(&repo, false, false);
    write(&repo, RECEIPT, &receipt(&base, &head, false).to_string());
    let fact = check(&repo, &request(&base, "HEAD"), WITNESS).unwrap();
    assert_eq!(
        fact.text().lines().last(),
        Some(concat!(
            "The receipt at review/witness.json reports that the witness failed at the base and failed at the candidate. ",
            "This reported failure supports keeping the finding open under this witness."
        ))
    );
    assert!(!fact.text().contains("supports resolution"));
}

#[test]
fn a_rewritten_witness_cannot_establish_resolution() {
    let repo = Repo::new();
    let (base, head) = case(&repo, true, true);
    write(&repo, RECEIPT, &receipt(&base, &head, true).to_string());
    let updated = "fn check_capacity() { assert_eq!(capacity_state(), 1); }\n";
    let fact = check(&repo, &request(&base, "HEAD"), updated).unwrap();
    assert!(
        fact.text()
            .contains("Witness evidence differs between the two revisions.")
    );
    assert!(fact.text().contains("Finding status unknown."));
    assert!(!fact.text().contains("review/witness.json"));
}

#[test]
fn stale_dirty_ignored_and_mismatched_receipts_stay_unknown() {
    let repo = Repo::new();
    let (base, head) = case(&repo, true, false);
    for (field, key, value) in [
        ("current", "source_commit", json!(base)),
        ("current", "clean", json!(false)),
        ("current", "outcome", json!("ignored")),
        ("prior", "outcome", json!("passed")),
    ] {
        let mut data = receipt(&base, &head, true);
        data[field][key] = value;
        write(&repo, RECEIPT, &data.to_string());
        let fact = check(&repo, &request(&base, "HEAD"), WITNESS).unwrap();
        assert!(
            fact.text().contains("Finding status unknown."),
            "{field} {key}: {}",
            fact.text()
        );
        assert!(!fact.text().contains("supports resolution"));
    }
    let mut different = receipt(&base, &head, true);
    different["witness_sha256"] = json!("different");
    write(&repo, RECEIPT, &different.to_string());
    assert!(
        check(&repo, &request(&base, "HEAD"), WITNESS)
            .unwrap()
            .text()
            .contains("Finding status unknown.")
    );
}

#[test]
fn over_budget_or_unrelated_observations_and_tainted_paths_fail_open() {
    let repo = Repo::new();
    let (base, head) = case(&repo, true, false);
    let candidate = request(&base, "HEAD");
    assert!(check(&repo, &candidate, "stale observation").is_none());
    assert!(check(&repo, &request(&head, &base), WITNESS).is_none());

    let mut private = request(&base, &head);
    private.receipt = Some(format!("review/{CANARY}.json"));
    assert!(check(&repo, &private, WITNESS).is_none());

    let mut malformed = receipt(&base, &head, true);
    malformed["unrecognised"] = json!(CANARY);
    write(&repo, RECEIPT, &malformed.to_string());
    let fact = check(&repo, &candidate, WITNESS).unwrap();
    assert!(fact.text().contains("Finding status unknown."));
    assert!(!fact.text().contains(CANARY));

    write(&repo, RECEIPT, &" ".repeat(5000));
    assert!(check(&repo, &candidate, WITNESS).is_none());
    write(&repo, PATH, &format!("{WITNESS}\n// Dirty"));
    assert!(check(&repo, &candidate, WITNESS).is_none());
}

#[test]
fn the_task_request_is_direct_root_bound_and_closes_on_edit() {
    let actor = SessionKey {
        client: HookClient::ClaudeCode,
        session: "review".into(),
        agent: None,
    };
    let mut sessions = Sessions::default();
    let policy = Policy::default();
    let root = "/case";
    let enabled = &[PromptDetector::FindingReview];
    let ask = "Re-review finding from prior to HEAD with witness tests/queue.rs and receipt review/witness.json";
    let clues = extract_prompt_with_detectors(ask, enabled).1;
    assert_eq!(
        clues.finding_review(),
        Some(("prior", "HEAD", PATH, Some(RECEIPT)))
    );
    assert!(clues.valid());
    assert!(
        extract_prompt_with_detectors(ask, &[])
            .1
            .finding_review()
            .is_none()
    );
    for control in [
        "Do not re-review finding from prior to HEAD with witness tests/queue.rs",
        "The note says re-review finding from prior to HEAD with witness tests/queue.rs.",
        "Re-review that finding on the current head.",
        "Re-review finding from prior to HEAD. With witness tests/queue.rs.",
        "Re-review finding from prior to HEAD with witness ../tests/queue.rs",
    ] {
        assert!(
            extract_prompt_with_detectors(control, enabled)
                .1
                .finding_review()
                .is_none(),
            "{control}"
        );
    }

    let task = TaskPayload::finding_review(&clues).unwrap();
    let update = |now| PromptUpdate {
        policy: &policy,
        now,
        ordinary_enabled: true,
        tasks: vec![TaskInstall {
            root,
            payload: task.clone(),
        }],
    };
    let permit = sessions
        .begin_hook_prompt(&actor, root, &policy, 1)
        .unwrap();
    assert_eq!(
        sessions.finish_hook_prompt(&actor, permit, update(1)),
        PromptFinish::Tasks
    );
    let ticket = sessions.ticket(&actor).unwrap();
    assert!(request_for(true, &sessions, &actor, root, &ticket).is_some());
    assert!(request_for(false, &sessions, &actor, root, &ticket).is_none());
    assert!(request_for(true, &sessions, &actor, "/other", &ticket).is_none());
    let permit = sessions
        .begin_hook_prompt(&actor, root, &policy, 2)
        .unwrap();
    sessions.task_boundary(&actor, TaskBoundary::Edit);
    assert_eq!(
        sessions.finish_hook_prompt(&actor, permit, update(2)),
        PromptFinish::Ordinary
    );
    assert!(request_for(true, &sessions, &actor, root, &ticket).is_none());
}
