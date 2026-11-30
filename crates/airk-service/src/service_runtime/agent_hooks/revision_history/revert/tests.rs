// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::service_runtime::agent_hooks::{budget::StopToken, revision_history::tests::Repo};
use airk_core::agent_assist::{
    hook::{HookClient, PromptDetector, extract_prompt_with_detectors},
    session::{Policy, PromptFinish, PromptUpdate, TaskBoundary, TaskInstall},
};
use std::{fs, sync::atomic::AtomicBool, time::Duration};

const FILE: &str = "src/queue.rs";
const POLICY: &str = "policy/control.txt";
const BEFORE: &str =
    "const ROUTE_GUARD: bool = true;\nconst FeatureFlag: bool = false;\nfn keep() {}\n";
const AFTER: &str =
    "const ROUTE_GUARD: bool = true;\nconst FeatureFlag: bool = true;\nfn keep() {}\n";
const OLD_LINE: &str = "const FeatureFlag: bool = false;";
const NEW_LINE: &str = "const FeatureFlag: bool = true;";
const CANARY: &str = "github_pat_syntheticcanaryvalue";
const OPAQUE: &str = "a38b06270cbea8dfc7c113dc5254bf4dadfe9449";

fn write(repo: &Repo, path: &str, text: &str) {
    let target = repo.root().join(path);
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(target, text).unwrap();
}

fn mark(path: &str, line: u32, text: &str) -> Observation {
    Observation {
        path: path.to_owned(),
        first_line: Some(line),
        last_line: Some(line),
        line_sha256: vec![line_sha256(text)],
    }
}

fn parent_and_original(repo: &Repo) -> (String, String) {
    write(repo, FILE, BEFORE);
    write(repo, POLICY, "Display policy\n");
    repo.git(&["add", "."]);
    let parent = repo.commit("initial");
    write(repo, FILE, AFTER);
    repo.git(&["add", "."]);
    let original = repo.commit("Enable the queue flag");
    (parent, original)
}

fn revert(repo: &Repo, original: &str) -> String {
    repo.git(&["revert", "--no-commit", original]);
    let reason = format!(
        "This reverts commit {original}.\n\nKeep \x60ROUTE_GUARD\x60 and \x60{POLICY}\x60 in effect.\nOpaque \x60{OPAQUE}\x60.\nPrivate \x60{CANARY}\x60."
    );
    repo.git(&[
        "commit",
        "-m",
        "Revert \"Enable the queue flag\"",
        "-m",
        &reason,
    ]);
    repo.git(&["rev-parse", "HEAD"])
}

fn collect(repo: &Repo, original: &str, witness: Observation) -> Option<VerifiedFact> {
    let stop = AtomicBool::new(false);
    let cutoff = Instant::now() + Duration::from_secs(30);
    let scan = ScanBudget::new(StopToken::new(&stop, Some(cutoff)), SCAN_LIMITS);
    prepare(
        repo.root(),
        original,
        &witness,
        &scan,
        cutoff,
        Wording {
            max_bytes: 1600,
            ..Wording::default()
        },
    )
}

#[test]
fn links_the_revert_checks_current_prerequisites_and_preserves_later_changes() {
    let repo = Repo::new();
    let (_, original) = parent_and_original(&repo);
    let reversal = revert(&repo, &original);
    write(&repo, FILE, &format!("{BEFORE}\nfn added_later() {{}}\n"));
    repo.git(&["add", "."]);
    let later = repo.commit("This later subject need not be shown");
    let witness = mark(FILE, 2, OLD_LINE);
    let fact = collect(&repo, &original, witness.clone()).unwrap();
    for expected in [
        format!(
            "Commit {original} was reverted by {reversal}. Both commits are ancestors of HEAD."
        ),
        "Reverted source hunk at src/queue.rs:1-3.".to_owned(),
        format!("Historical revert message at {reversal}."),
        "Prerequisite identifier ROUTE_GUARD appears in the checked HEAD source.".to_owned(),
        "Prerequisite path present at HEAD: policy/control.txt.".to_owned(),
        format!("Later same-file commits to keep separate from the reversal: {later}."),
    ] {
        assert!(
            fact.text().contains(&expected),
            "missing {expected}\n{}",
            fact.text()
        );
    }
    assert_eq!(fact.root(), repo.root().canonicalize().unwrap());
    for withheld in [
        CANARY,
        OPAQUE,
        "This later subject",
        "Enable the queue flag",
        "Keep ROUTE_GUARD",
    ] {
        assert!(!fact.text().contains(withheld), "{withheld}");
    }

    repo.git(&["rm", POLICY]);
    repo.commit("Remove the prerequisite document");
    let absent = collect(&repo, &original, witness).unwrap();
    assert!(
        absent
            .text()
            .contains("A named prerequisite path is absent at HEAD.")
    );
    assert!(!absent.text().contains(POLICY));
}

#[test]
fn a_revert_of_the_revert_and_a_manual_reapply_both_deliver_nothing() {
    for canonical in [true, false] {
        let repo = Repo::new();
        let (_, original) = parent_and_original(&repo);
        let reversal = revert(&repo, &original);
        if canonical {
            repo.git(&["revert", "--no-edit", &reversal]);
        } else {
            write(&repo, FILE, &format!("{AFTER}\nfn later_edit() {{}}\n"));
            repo.git(&["add", "."]);
            repo.commit("Restore the flag by editing the source");
        }
        assert!(collect(&repo, &original, mark(FILE, 2, NEW_LINE)).is_none());
    }
}

#[test]
fn ancestry_requires_a_completed_walk_and_the_same_file_transition() {
    let repo = Repo::new();
    let (parent, original) = parent_and_original(&repo);
    repo.git(&["checkout", "--detach", &parent]);
    let fact = collect(&repo, &original, mark(FILE, 2, OLD_LINE)).unwrap();
    assert_eq!(
        fact.text(),
        format!("Commit {original} is not on this branch.")
    );

    repo.git(&["checkout", "--detach", &original]);
    let message = format!("This reverts commit {original}.");
    write(
        &repo,
        "ordinary.txt",
        "Edit on the branch but not the source file.",
    );
    repo.git(&["add", "."]);
    repo.git(&["commit", "-m", "Unrelated commit", "-m", &message]);
    assert!(collect(&repo, &original, mark(FILE, 2, NEW_LINE)).is_none());

    let stop = AtomicBool::new(false);
    let cutoff = Instant::now() + Duration::from_secs(30);
    let scan = ScanBudget::new(StopToken::new(&stop, Some(cutoff)), SCAN_LIMITS);
    let mut store = Store::open_verified(repo.root(), &stop, cutoff).unwrap();
    let head = store.resolve("HEAD").unwrap().commit;
    let named = store.resolve(&original).unwrap().commit;
    assert!(history(&mut store, head, named, 1, &scan).is_none());
}

#[test]
fn a_dirty_file_stale_read_or_read_elsewhere_in_the_file_leaves_no_hint() {
    let repo = Repo::new();
    let (_, original) = parent_and_original(&repo);
    revert(&repo, &original);
    write(
        &repo,
        FILE,
        &format!("{BEFORE}\nfn other() {{}}\nfn distant() {{}}\n"),
    );
    repo.git(&["add", "."]);
    repo.commit("Add a separate declaration");
    assert!(collect(&repo, &original, mark(FILE, 5, "fn distant() {}")).is_none());
    assert!(collect(&repo, &original, mark(FILE, 2, NEW_LINE)).is_none());
    write(&repo, FILE, &format!("{BEFORE}\nDirty file"));
    assert!(collect(&repo, &original, mark(FILE, 2, OLD_LINE)).is_none());
}

#[test]
fn only_a_positive_named_commit_request_installs_the_current_task() {
    let actor = SessionKey {
        client: HookClient::ClaudeCode,
        session: "restore".into(),
        agent: None,
    };
    let mut sessions = Sessions::default();
    let policy = Policy::default();
    let root = "/case";
    let enabled = &[PromptDetector::RestoreReverted];
    let id = "7238d340f122b84fc23352d6dda323a8e559c141";
    let prompt = format!("Restore reverted commit {id}");
    let clues = extract_prompt_with_detectors(&prompt, enabled).1;
    assert_eq!(clues.restore_reverted(), Some(id));
    assert!(clues.valid());
    assert!(
        extract_prompt_with_detectors(&prompt, &[])
            .1
            .restore_reverted()
            .is_none()
    );
    for control in [
        "The parser fails. Add the bounds check back.".to_owned(),
        format!("The note says 'Restore commit {id}'."),
        format!("Do not restore commit {id}"),
        "Restore reverted commit 123def0".to_owned(),
    ] {
        assert!(
            extract_prompt_with_detectors(&control, enabled)
                .1
                .restore_reverted()
                .is_none(),
            "{control}"
        );
    }

    let update = |now| PromptUpdate {
        policy: &policy,
        now,
        ordinary_enabled: true,
        tasks: vec![TaskInstall {
            root,
            payload: TaskPayload::RestoreReverted(id.to_owned()),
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
