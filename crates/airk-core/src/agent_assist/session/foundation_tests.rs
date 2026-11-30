// SPDX-License-Identifier: Apache-2.0

use super::*;

fn key() -> SessionKey {
    SessionKey {
        client: HookClient::ClaudeCode,
        session: "sample".into(),
        agent: None,
    }
}

fn finish(
    sessions: &mut Sessions,
    key: &SessionKey,
    permit: PromptPermit,
    enabled: bool,
) -> PromptFinish {
    sessions.finish_hook_prompt(
        key,
        permit,
        PromptUpdate {
            policy: &Policy::default(),
            now: 2,
            ordinary_enabled: enabled,
            tasks: vec![TaskInstall {
                root: "/root",
                payload: TaskPayload::ConfigurationLaunch("sample".into()),
            }],
        },
    )
}

#[test]
fn lookup_crossing_edit_or_compaction_cannot_reopen_task_even_for_first_prompt() {
    for boundary in [TaskBoundary::Edit, TaskBoundary::Compact] {
        let mut sessions = Sessions::default();
        let key = key();
        let old = sessions
            .begin_hook_prompt(&key, "/root", &Policy::default(), 1)
            .unwrap();
        sessions.task_boundary(&key, boundary);
        assert_eq!(
            finish(&mut sessions, &key, old, true),
            PromptFinish::Ordinary
        );
        assert!(
            sessions
                .task_slot(&key, TaskKind::ConfigurationLaunch, "/root")
                .is_none()
        );
        let new = sessions
            .begin_hook_prompt(&key, "/root", &Policy::default(), 2)
            .unwrap();
        assert_eq!(finish(&mut sessions, &key, new, true), PromptFinish::Tasks);
        assert!(
            sessions
                .task_slot(&key, TaskKind::ConfigurationLaunch, "/root")
                .is_some()
        );
        assert!(
            sessions
                .task_slot(&key, TaskKind::ConfigurationLaunch, "/other")
                .is_none()
        );
        sessions.task_boundary(&key, boundary);
        assert!(
            sessions
                .task_slot(&key, TaskKind::ConfigurationLaunch, "/root")
                .is_none()
        );
    }
}

#[test]
fn disabled_prompt_and_end_prevent_an_older_lookup_from_installing() {
    let mut sessions = Sessions::default();
    let key = key();
    let policy = Policy::default();
    let old = sessions
        .begin_hook_prompt(&key, "/root", &policy, 1)
        .unwrap();
    let disabled = sessions
        .begin_hook_prompt(&key, "/root", &policy, 1)
        .unwrap();
    assert_eq!(finish(&mut sessions, &key, old, true), PromptFinish::Stale);
    assert_eq!(
        finish(&mut sessions, &key, disabled, false),
        PromptFinish::Ordinary
    );
    let ended = sessions
        .begin_hook_prompt(&key, "/root", &policy, 1)
        .unwrap();
    sessions.end(&key);
    let current = sessions
        .begin_hook_prompt(&key, "/root", &policy, 2)
        .unwrap();
    assert_eq!(
        finish(&mut sessions, &key, current, true),
        PromptFinish::Tasks
    );
    assert_eq!(
        finish(&mut sessions, &key, ended, true),
        PromptFinish::Stale
    );
}

#[test]
fn a_cwd_round_trip_invalidates_only_that_pending_actor() {
    let mut sessions = Sessions::default();
    let key = key();
    let other = SessionKey {
        agent: Some("reader".into()),
        ..key.clone()
    };
    let policy = Policy::default();
    sessions.observe(&policy, &key, "/root", 1);
    let old = sessions
        .begin_hook_prompt(&key, "/root", &policy, 1)
        .unwrap();
    let unaffected = sessions
        .begin_hook_prompt(&other, "/root", &policy, 1)
        .unwrap();
    sessions.observe(&policy, &key, "/other", 1);
    sessions.observe(&policy, &key, "/root", 2);
    assert_eq!(finish(&mut sessions, &key, old, true), PromptFinish::Stale);
    assert_eq!(
        finish(&mut sessions, &other, unaffected, true),
        PromptFinish::Tasks
    );
}
