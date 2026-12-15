// SPDX-License-Identifier: Apache-2.0
//! Keep the permission chosen for a conversation apart from the saved preference.
use super::*;
use airk_core::agent_assist::settings::workbench_permissions::{
    AgentCli, AgentPermissionPolicy, PermissionChange, PermissionLevel as Level,
};
use std::sync::{Arc, Mutex};

const READ_ONLY_SAVE: &str = "Read only applies to this conversation and cannot be saved as the default. Choose another permission with /mode to save one.";

fn policy(saved_level: Option<Level>, full_access_acknowledged: bool) -> AgentPermissionPolicy {
    AgentPermissionPolicy {
        agent: AgentCli::Codex,
        settings_revision: "revision-1".into(),
        saved_level,
        full_access_acknowledged,
    }
}

/// An idle Codex conversation whose owner answers from independent settings.
fn conversation(root: &Path, settings: &Arc<Mutex<AgentPermissionPolicy>>) -> Chat {
    const SUPPORTED: [Level; 3] = [Level::FullAccess, Level::Automatic, Level::AskBeforeEditing];
    let seed = Incarnation::from_bytes([1; 16]);
    let cursor = WorkbenchTurnCursor {
        owner_id: seed,
        conversation_id: seed,
        click_id: seed,
        sequence: 0,
    };
    let mut chat = console_with_active_turn(root, &cursor, seed);
    chat.active = None;
    chat.adapter = "codex".into();
    let settings = Arc::clone(settings);
    chat.owner.fixture_exchange = Some(Box::new(move |request| {
        let mut policy = settings.lock().unwrap();
        let draft = match request {
            Request::ReviewPermission(query) => {
                assert_eq!(query.agent, AgentCli::Codex);
                query.draft
            }
            Request::UpdatePermission(update) => {
                assert_eq!(update.expected_revision, policy.settings_revision);
                match update.change {
                    PermissionChange::Save { level } => policy.saved_level = Some(level),
                    PermissionChange::Clear => policy.saved_level = None,
                    PermissionChange::AcknowledgeFullAccess => {
                        policy.full_access_acknowledged = true
                    }
                    PermissionChange::RevokeFullAccess => policy.full_access_acknowledged = false,
                }
                policy.settings_revision.push('+');
                None
            }
            Request::CloseOwner {} => return Outcome::OwnerClosed {},
            request => panic!(
                "unexpected owner request: {}",
                serde_json::to_value(request).unwrap()
            ),
        };
        Outcome::PermissionReviewed {
            review: policy.review(draft, &SUPPORTED),
        }
    }));
    chat
}

fn run(chat: &mut Chat, line: &str) -> (Result<(), ErrorLine>, String) {
    let mut stdin = Cursor::new([]);
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let mut io = Io {
        read_attempt: None,
        stdin: &mut stdin,
        stdout: &mut stdout,
        stderr: &mut stderr,
        full_responses: false,
        window: None,
    };
    let mut cx = Context {
        output: Output::Text,
        io: &mut io,
    };
    let result = chat.line(&mut cx, line.into(), |_| panic!("unexpected form"));
    (result, String::from_utf8(stderr).unwrap())
}

#[test]
fn read_only_is_shown_as_the_current_choice_and_is_never_saved() {
    let root = tempfile::tempdir().unwrap();
    for saved in [None, Some(Level::Automatic)] {
        let settings = Arc::new(Mutex::new(policy(saved, false)));
        let mut chat = conversation(root.path(), &settings);
        for line in ["/mode inherit", "/mode read-only"] {
            run(&mut chat, line).0.unwrap();
        }

        let (shown, text) = run(&mut chat, "/mode");
        shown.unwrap();
        assert!(text.starts_with("Read only (this conversation)."), "{text}");
        let preference = if saved.is_some() {
            "Saved preference: Edit automatically."
        } else {
            "Saved preference: None. The factory default is Full access."
        };
        assert!(text.contains(preference), "{text}");
        assert!(!text.contains("Effective"), "{text}");

        let before = settings.lock().unwrap().clone();
        let refused = run(&mut chat, "/mode save").0.unwrap_err();
        assert_eq!(refused.message, READ_ONLY_SAVE);
        assert_eq!(*settings.lock().unwrap(), before);
        assert_eq!(chat.edit_mode(), Some(EditMode::ReadOnly));
    }
}

#[test]
fn changing_the_saved_preference_keeps_read_only_on() {
    let root = tempfile::tempdir().unwrap();
    for (change, acknowledged) in [
        ("/mode clear", true),
        ("/mode revoke", true),
        ("/mode acknowledge", false),
    ] {
        let settings = Arc::new(Mutex::new(policy(None, acknowledged)));
        let mut chat = conversation(root.path(), &settings);
        for line in ["/mode inherit", "/mode read-only", change] {
            run(&mut chat, line).0.unwrap();
        }
        assert_eq!(chat.edit_mode(), Some(EditMode::ReadOnly), "{change}");
    }
    // An explicit choice still replaces it, and that one can be saved.
    let settings = Arc::new(Mutex::new(policy(None, false)));
    let mut chat = conversation(root.path(), &settings);
    for line in ["/mode read-only", "/mode ask", "/mode save"] {
        run(&mut chat, line).0.unwrap();
    }
    assert_eq!(chat.edit_mode(), Some(EditMode::AskBeforeEditing));
    assert_eq!(
        settings.lock().unwrap().saved_level,
        Some(Level::AskBeforeEditing)
    );
}

#[test]
fn read_only_stays_on_for_an_agent_that_cannot_enforce_it() {
    use airk_core::workbench_owner::WorkbenchClientCapability;
    let root = tempfile::tempdir().unwrap();
    let settings = Arc::new(Mutex::new(policy(None, true)));
    let mut chat = conversation(root.path(), &settings);
    run(&mut chat, "/mode read-only").0.unwrap();
    for (edit_modes, offered) in [
        (vec![EditMode::FullAccess, EditMode::ReadOnly], true),
        (vec![EditMode::FullAccess], false),
    ] {
        chat.clients = vec![WorkbenchClientCapability {
            permission: None,
            vendor_version: None,
            adapter_id: "codex".into(),
            adapter_version: "fixture".into(),
            destination: "fixture agent".into(),
            executable: Some("codex.exe".into()),
            available: true,
            edit_modes,
            status_label: None,
            write_root_enforced: false,
            children_available: false,
            billing: WorkbenchBilling::Unknown,
        }];
        let text = run(&mut chat, "/mode").1;
        assert!(text.starts_with("Read only (this conversation)."), "{text}");
        assert_eq!(
            text.contains("Read only is not available for Codex."),
            !offered
        );
        assert_eq!(chat.edit_mode(), offered.then_some(EditMode::ReadOnly));
    }
}
