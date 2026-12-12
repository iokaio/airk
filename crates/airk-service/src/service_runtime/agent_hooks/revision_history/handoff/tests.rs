// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::service_runtime::agent_hooks::{budget::StopToken, revision_history::tests::Repo};
use airk_core::agent_assist::{
    hook::{HookClient, PromptDetector, extract_prompt_with_detectors},
    session::{Policy, PromptFinish, PromptUpdate, TaskInstall},
};
use std::{fs, sync::atomic::AtomicBool, time::Duration};

#[test]
fn pending_lines_exclude_logs_hidden_examples_and_next_headings() {
    let stop = AtomicBool::new(false);
    let scan = ScanBudget::new(StopToken::new(&stop, None), SCAN_LIMITS);
    for completed in [
        "## Run log\n1. built\n",
        "## Remaining risk accepted\n1. recorded\n",
        "## Next steps\n# Done\n1. completed\n",
        "## Next steps\n#### Done\n1. completed\n",
        "## Next steps\nDone\n====\n1. completed\n",
        "## Next steps\n    - [ ] example\n",
        "- [ ] example with no action heading\n",
        "~~~~\n~~~\n## Next steps\n1. example in a longer fence\n~~~~\n",
        "<!--\n## Next steps\n1. commented example\n-->\n",
    ] {
        assert!(pending_lines(completed, &scan).is_none(), "{completed}");
    }
    assert_eq!(
        pending_lines(
            "## Next steps\n1. Switch index\n- [x] Backed up\n- [ ] Check output\n## Run log\n1. built\n",
            &scan,
        ),
        Some(vec![2, 4])
    );
}

#[test]
fn markdown_receipt_must_be_an_adjacent_plain_source_declaration() {
    let stop = AtomicBool::new(false);
    let scan = ScanBudget::new(StopToken::new(&stop, None), SCAN_LIMITS);
    let head = "1111111111111111111111111111111111111111";
    let stale = "2222222222222222222222222222222222222222";
    for (document, line, expected) in [
        (
            format!("Source commit:\n\x60{stale}\x60\n"),
            2,
            recognizers::Comparison::Different,
        ),
        (
            format!("Source commit:\n\x60{head}\x60\n"),
            2,
            recognizers::Comparison::Unknown,
        ),
        (
            format!("Not built from:\n\x60{stale}\x60\n"),
            2,
            recognizers::Comparison::Unknown,
        ),
        (
            format!("Previous source commit:\n\x60{stale}\x60\n"),
            2,
            recognizers::Comparison::Unknown,
        ),
        (
            format!("~~~\nSource commit:\n\x60{stale}\x60\n~~~\n"),
            3,
            recognizers::Comparison::Unknown,
        ),
    ] {
        assert_eq!(
            markdown_receipt(&document, line, head, &scan),
            Some(expected)
        );
    }
}

#[test]
fn a_forged_object_name_does_not_create_a_renderable_commit_id() {
    let repo = Repo::new();
    let commit = repo.commit("one");
    let fake = "0123456789abcdef0123456789abcdef01234567";
    let objects = repo.root().join(".git/objects");
    fs::create_dir_all(objects.join(&fake[..2])).unwrap();
    fs::copy(
        objects.join(&commit[..2]).join(&commit[2..]),
        objects.join(&fake[..2]).join(&fake[2..]),
    )
    .unwrap();
    let stop = AtomicBool::new(false);
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut reader = store::Store::open_verified(repo.root(), &stop, deadline).unwrap();
    let actual = reader.resolve(&commit).unwrap();
    let proof = reader.commit_proof(actual.commit).unwrap();
    assert!(render_token(TokenKind::GitCommit(proof), &commit).is_some());
    assert!(render_token(TokenKind::GitCommit(proof), fake).is_none());
    assert_eq!(reader.resolve(fake), Err(store::Error::Corrupt));
}

#[test]
fn switch_and_prompt_permit_control_the_worktree_bound_request() {
    let mut sessions = Sessions::default();
    let key = SessionKey {
        client: HookClient::ClaudeCode,
        session: "test".to_owned(),
        agent: None,
    };
    let policy = Policy::default();
    let root = "/work";
    let detector = [PromptDetector::ChangeHandoff];
    let (_, ordinary) = extract_prompt_with_detectors("Summarize the handoff.", &detector);
    assert!(TaskPayload::change_handoff(&ordinary).is_none());

    let (_, clues) =
        extract_prompt_with_detectors("Prepare a handoff from baseline to HEAD", &detector);
    let payload = TaskPayload::change_handoff(&clues).unwrap();
    let permit = sessions.begin_hook_prompt(&key, root, &policy, 1).unwrap();
    assert_eq!(
        sessions.finish_hook_prompt(
            &key,
            permit,
            PromptUpdate {
                policy: &policy,
                now: 1,
                ordinary_enabled: true,
                tasks: vec![TaskInstall { root, payload }],
            }
        ),
        PromptFinish::Tasks
    );
    let ticket = sessions.ticket(&key).unwrap();
    assert!(request_for(false, &sessions, &key, root, &ticket).is_none());
    assert!(request_for(true, &sessions, &key, "/other", &ticket).is_none());
    let (_, request) = request_for(true, &sessions, &key, root, &ticket).unwrap();
    assert_eq!((&*request.base, &*request.head), ("baseline", "HEAD"));
    sessions.new_turn(&key);
    assert!(request_for(true, &sessions, &key, root, &ticket).is_none());
}
