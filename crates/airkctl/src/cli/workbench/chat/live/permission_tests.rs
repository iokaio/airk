// SPDX-License-Identifier: Apache-2.0
//! Keep the permission chosen for a conversation apart from the saved preference.
use super::{test_chat::console_with_active_turn, *};
use airk_core::{
    agent_assist::settings::workbench_permissions::{
        AgentCli, AgentPermissionPolicy, PermissionChange, PermissionLevel as Level,
    },
    workbench_packet::freeze_turn,
};
use serde_json::json;
use std::sync::{Arc, Mutex};
use std::{io::Cursor, path::Path};

#[test]
fn terminal_shows_the_proposed_change_before_permission_choices() {
    let root = tempfile::tempdir().unwrap();
    let policy = Arc::new(Mutex::new(policy(Some(Level::AskBeforeEditing), false)));
    let mut chat = conversation(root.path(), &policy);
    let id = Incarnation::from_bytes([8; 16]);
    let seed = Incarnation::from_bytes([1; 16]);
    for (agent, label, proposed, total) in [
        ("claude", "after", "date = settlement", 17),
        (
            "codex",
            "patch",
            "-submitted
+settlement",
            80,
        ),
        ("copilot", "content", "date = settlement", 17),
    ] {
        chat.adapter = agent.into();
        let event = serde_json::from_value(json!({
            "kind": "permission_request",
            "cursor": {"owner_id":seed,"conversation_id":seed,"click_id":seed,"sequence":1},
            "permission_id":id, "child_id":null, "action":"Edit file",
            "options":[{"choice_id":"deny","label":"Deny"},{"choice_id":"allow","label":"Allow once"}],
            "target_path":"fixture.txt", "target_root":null, "outside_write_root":false,
            "review":{
                "sections":[{"label":label,"text":proposed}],
                "shown_bytes":proposed.len(), "total_bytes":total
            }
        })).unwrap();
        chat.pending.insert(id, event);
        chat.permission_menu = vec![(id, "deny".into()), (id, "allow".into())];
        let page = super::views::Panels::permissions(&chat).list(0);
        let recorded = page
            .find(proposed)
            .unwrap_or_else(|| panic!("{agent}: {page}"));
        assert!(recorded < page.find("1  Deny").unwrap(), "{agent}: {page}");
        assert!(page.contains("2  Allow once"), "{agent}: {page}");
        if total > proposed.len() {
            assert!(
                page.contains(&format!("{} of {total} bytes", proposed.len())),
                "{page}"
            );
        }
    }
}

#[test]
fn terminal_lists_a_codex_file_item_and_refuses_any_invalid_target() {
    let root = tempfile::tempdir().unwrap();
    let settings = Arc::new(Mutex::new(policy(Some(Level::AskBeforeEditing), false)));
    let mut chat = conversation(root.path(), &settings);
    let id = Incarnation::from_bytes([8; 16]);
    let seed = Incarnation::from_bytes([1; 16]);
    for (second, refusal) in [
        ("scripts/test_docs_linkcheck.py", None),
        (
            "../test_docs_linkcheck.py",
            Some("../test_docs_linkcheck.py is outside the working folder."),
        ),
        (
            "scripts/test_docs_linkcheck.py",
            Some("scripts/test_docs_linkcheck.py is missing."),
        ),
        ("scripts/new/test_docs_linkcheck.py", None),
        (
            "../outside/new/test_docs_linkcheck.py",
            Some("../outside/new/test_docs_linkcheck.py is outside the working folder."),
        ),
    ] {
        let mut options = vec![json!({"choice_id":"deny","label":"Deny"})];
        if refusal.is_none() {
            options.push(json!({"choice_id":"allow","label":"Allow once"}));
        }
        let event = serde_json::from_value(json!({
            "kind":"permission_request",
            "cursor":{"owner_id":seed,"conversation_id":seed,"click_id":seed,"sequence":1},
            "permission_id":id,"child_id":null,"action":"File changes","options":options,
            "target_path":null,"target_root":null,"outside_write_root":null,
            "review":{
                "files":{"paths":["scripts/docs_linkcheck.py",second],"refusal":refusal},
                "sections":[{"label":"patch","file_index":0,"text":"+link"},{"label":"patch","file_index":1,"text":"+test"}],
                "shown_bytes":10,"total_bytes":10
            }
        })).expect("decode the live two-file request");
        chat.pending.insert(id, event);
        chat.permission_menu = options
            .iter()
            .map(|row| (id, row["choice_id"].as_str().unwrap().into()))
            .collect();
        let pane = super::views::Panels::permissions(&chat).list(0);
        assert!(pane.contains("2 files"), "{pane}");
        assert!(pane.contains("scripts/docs_linkcheck.py\n+link"), "{pane}");
        assert!(pane.contains(&format!("{second}\n+test")), "{pane}");
        assert_eq!(pane.contains("2  Allow once"), refusal.is_none(), "{pane}");
        if let Some(refusal) = refusal {
            assert!(pane.contains(refusal), "{pane}");
        }
    }
}

const READ_ONLY_SAVE: &str = "Read only applies to this conversation and cannot be saved as the default. Choose another permission with /mode to save one.";

const ALL_LEVELS: [Level; 3] = [Level::FullAccess, Level::Automatic, Level::AskBeforeEditing];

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
    conversation_with(root, settings, &ALL_LEVELS)
}

fn conversation_with(
    root: &Path,
    settings: &Arc<Mutex<AgentPermissionPolicy>>,
    supported: &[Level],
) -> Chat {
    let supported = supported.to_vec();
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
            Request::PrepareTurn(input) => {
                assert_eq!(input.edit_mode, EditMode::ReadOnly);
                assert_eq!(input.turn_kind, TurnKind::ReadOnly);
                let result = freeze_turn(
                    &input.draft,
                    input.viewed_revision,
                    Incarnation::from_bytes([7; 16]),
                );
                return serde_json::from_value(json!({
                    "status": "turn_prepared",
                    "result": result,
                    "billing": "unknown",
                    "binding": {
                        "adapter_id": input.adapter_id, "adapter_version": "fixture",
                        "executable": "fixture-agent", "destination": input.draft.destination,
                        "working_directory": input.working_directory, "intended_write_folder": null,
                        "history": {"kind":"fresh"}, "turn_kind": "read_only",
                        "effective_edit_mode": "read_only",
                    },
                }))
                .unwrap();
            }
            Request::WorkbenchAdmissionClaim(_) => return Outcome::WorkbenchAdmissionHeld {},
            Request::Send(input) => {
                assert_eq!(input.edit_mode, EditMode::ReadOnly);
                assert_eq!(input.turn_kind, TurnKind::ReadOnly);
                assert!(!input.allow_subagents);
                return Outcome::Refused {
                    code: "fixture_received_read_only_send".into(),
                    retryable: false,
                };
            }
            Request::CloseOwner {} => return Outcome::OwnerClosed {},
            request => panic!(
                "unexpected owner request: {}",
                serde_json::to_value(request).unwrap()
            ),
        };
        Outcome::PermissionReviewed {
            review: policy.review(draft, &supported),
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
    for saved in [Some(Level::Automatic), None] {
        let settings = Arc::new(Mutex::new(policy(saved, false)));
        let mut chat = conversation(root.path(), &settings);
        run(&mut chat, "/mode inherit").0.unwrap();
        chat.clients = vec![capability(
            "codex",
            vec![EditMode::Automatic, EditMode::ReadOnly],
        )];
        let (shown, choices) = run(&mut chat, "/mode");
        shown.unwrap();
        assert!(
            choices.contains("Choose Read only with /mode read-only."),
            "{choices}"
        );
        run(&mut chat, "/mode read-only").0.unwrap();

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

        chat.draft.attachment_budget_bytes = None;
        let observation = search_fixture::published_observation(false, 1);
        chat.scope
            .use_search_binding_fixture(search::SearchBinding::read(&observation).unwrap());
        let (preview, text) = run(&mut chat, "/preview");
        preview.unwrap();
        assert!(text.contains("Write access: Read only"), "{text}");
        run(&mut chat, "/send").0.unwrap();
        let confirm = format!("SEND {}", challenge_text(&chat.confirmation.unwrap()));
        let refused = run(&mut chat, &confirm).0.unwrap_err();
        assert_eq!(refused.code, "fixture_received_read_only_send");
        assert_eq!(*settings.lock().unwrap(), before);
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

fn capability(
    adapter: &str,
    edit_modes: Vec<EditMode>,
) -> airk_core::workbench_owner::WorkbenchClientCapability {
    airk_core::workbench_owner::WorkbenchClientCapability {
        permission: None,
        vendor_version: None,
        adapter_id: adapter.into(),
        adapter_version: "fixture".into(),
        destination: "fixture agent".into(),
        executable: Some("agent.exe".into()),
        available: true,
        edit_modes,
        status_label: None,
        write_root_enforced: false,
        children_available: false,
        billing: WorkbenchBilling::Unknown,
    }
}

#[test]
fn read_only_stays_on_for_an_agent_that_cannot_enforce_it() {
    let root = tempfile::tempdir().unwrap();
    let settings = Arc::new(Mutex::new(policy(None, true)));
    let mut chat = conversation(root.path(), &settings);
    run(&mut chat, "/mode read-only").0.unwrap();
    for (edit_modes, offered) in [
        (vec![EditMode::FullAccess, EditMode::ReadOnly], true),
        (vec![EditMode::FullAccess], false),
    ] {
        chat.clients = vec![capability("codex", edit_modes)];
        let text = run(&mut chat, "/mode").1;
        assert!(text.starts_with("Read only (this conversation)."), "{text}");
        assert_eq!(
            text.contains("Read only is not available for Codex."),
            !offered
        );
        assert_eq!(chat.edit_mode(), offered.then_some(EditMode::ReadOnly));
    }
}

/// Pick an agent as `/client` does. Its preview fails here, because no service answers.
fn pick(chat: &mut Chat, offered: Vec<EditMode>) -> String {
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
    chat.use_client(&mut cx, capability("claude", offered))
        .unwrap_err();
    String::from_utf8(stderr).unwrap()
}

#[test]
fn another_agent_gets_its_own_permission_and_a_change_is_said() {
    const UNAVAILABLE: &str =
        "Permission unavailable. Choose one with /mode before the next preview.";
    let root = tempfile::tempdir().unwrap();
    let every = vec![
        EditMode::FullAccess,
        EditMode::Automatic,
        EditMode::AskBeforeEditing,
        EditMode::ReadOnly,
    ];
    for (choice, saved, offered, now, said) in [
        (
            "/mode ask",
            Level::FullAccess,
            every.clone(),
            Some(EditMode::FullAccess),
            "Permission changed from Ask before editing to Full access.",
        ),
        (
            "/mode full",
            Level::Automatic,
            every.clone(),
            Some(EditMode::Automatic),
            "Permission changed from Full access to Edit automatically.",
        ),
        (
            "/mode ask",
            Level::AskBeforeEditing,
            every.clone(),
            Some(EditMode::AskBeforeEditing),
            "",
        ),
        (
            "/mode read-only",
            Level::FullAccess,
            every.clone(),
            Some(EditMode::ReadOnly),
            "",
        ),
        // This agent cannot enforce Read only, which stays on.
        (
            "/mode read-only",
            Level::FullAccess,
            vec![EditMode::FullAccess],
            None,
            UNAVAILABLE,
        ),
        // Nothing is known about what this agent can do.
        ("/mode ask", Level::FullAccess, vec![], None, UNAVAILABLE),
    ] {
        let settings = Arc::new(Mutex::new(policy(Some(Level::FullAccess), true)));
        let mut chat = conversation(root.path(), &settings);
        run(&mut chat, choice).0.unwrap();
        chat.clients = vec![
            capability("codex", every.clone()),
            capability("claude", offered.clone()),
        ];
        let mut other = policy(Some(saved), true);
        other.agent = AgentCli::Claude;
        chat.owner.fixture_exchange = Some(Box::new(move |request| match request {
            Request::ReviewPermission(query) => {
                assert_eq!((query.agent, query.draft), (AgentCli::Claude, None));
                Outcome::PermissionReviewed {
                    review: other.review(None, &ALL_LEVELS),
                }
            }
            Request::CloseOwner {} => Outcome::OwnerClosed {},
            _ => panic!("unexpected owner request"),
        }));
        let text = pick(&mut chat, offered);
        assert_eq!(chat.adapter, "claude");
        assert_eq!(chat.edit_mode(), now, "{choice}");
        assert_eq!(text.trim_end(), said, "{choice}");
    }
}

#[test]
fn the_first_agent_of_a_conversation_says_its_permission() {
    let root = tempfile::tempdir().unwrap();
    for (offered, said) in [
        (vec![EditMode::Automatic], "Permission: Edit automatically."),
        (
            vec![],
            "Permission unavailable. Choose one with /mode before the next preview.",
        ),
    ] {
        let settings = Arc::new(Mutex::new(policy(None, true)));
        let mut chat = conversation(root.path(), &settings);
        chat.adapter.clear();
        chat.mode = None;
        chat.permission = None;
        let mut other = policy(Some(Level::Automatic), true);
        other.agent = AgentCli::Claude;
        chat.owner.fixture_exchange = Some(Box::new(move |request| match request {
            Request::CloseOwner {} => Outcome::OwnerClosed {},
            _ => Outcome::PermissionReviewed {
                review: other.review(None, &ALL_LEVELS),
            },
        }));
        assert_eq!(pick(&mut chat, offered).trim_end(), said);
    }
}

#[test]
fn an_agent_whose_permission_cannot_be_read_is_not_chosen() {
    let root = tempfile::tempdir().unwrap();
    let settings = Arc::new(Mutex::new(policy(Some(Level::FullAccess), true)));
    let mut chat = conversation(root.path(), &settings);
    run(&mut chat, "/mode ask").0.unwrap();
    chat.owner.fixture_exchange = Some(Box::new(|request| match request {
        Request::CloseOwner {} => Outcome::OwnerClosed {},
        _ => Outcome::Refused {
            code: "workbench_permission_policy_unavailable".into(),
            retryable: true,
        },
    }));
    assert_eq!(pick(&mut chat, vec![EditMode::FullAccess]), "");
    assert_eq!(chat.adapter, "codex");
    assert_eq!(chat.edit_mode(), Some(EditMode::AskBeforeEditing));
}

/// Reopen the way `Chat::open` does: the kept options and a review of the fresh policy.
fn reopened(past: &mut Chat, root: &Path, saved: Option<Level>, supported: &[Level]) -> Chat {
    let options = past.kept_options(past.project.id, past.indexes.clone());
    assert_eq!(options.adapter.as_deref(), Some("codex"));
    let settings = Arc::new(Mutex::new(policy(saved, true)));
    let mut fresh = conversation_with(root, &settings, supported);
    fresh.mode = options.edit_mode;
    fresh.permission = Some(
        permissions::query(
            &mut fresh.owner,
            &fresh.scope,
            "codex",
            permissions::draft(options.edit_mode),
        )
        .unwrap(),
    );
    past.restore_local(&mut fresh).unwrap();
    fresh
}

#[test]
fn reconnect_keeps_the_permission_chosen_for_this_conversation() {
    let root = tempfile::tempdir().unwrap();
    for (choice, kept) in [
        ("/mode read-only", EditMode::ReadOnly),
        ("/mode ask", EditMode::AskBeforeEditing),
        ("/mode auto", EditMode::Automatic),
        // Nothing was chosen for this conversation, so the saved level applies.
        ("/mode inherit", EditMode::FullAccess),
    ] {
        let settings = Arc::new(Mutex::new(policy(Some(Level::FullAccess), true)));
        let mut past = conversation(root.path(), &settings);
        run(&mut past, choice).0.unwrap();
        past.draft.prompt = "unsent text".into();
        let fresh = reopened(&mut past, root.path(), Some(Level::FullAccess), &ALL_LEVELS);
        assert_eq!(fresh.draft.prompt, "unsent text");
        assert_eq!(fresh.edit_mode(), Some(kept), "{choice}");
        assert_eq!(
            fresh.permission_after(past.edit_mode()),
            format!("Permission: {}.", fresh.edit_mode_label())
        );
    }
}

#[test]
fn reconnect_uses_and_names_the_stricter_level_when_the_choice_is_no_longer_offered() {
    let root = tempfile::tempdir().unwrap();
    let settings = Arc::new(Mutex::new(policy(None, true)));
    let mut past = conversation(root.path(), &settings);
    run(&mut past, "/mode auto").0.unwrap();

    let stricter = [Level::FullAccess, Level::AskBeforeEditing];
    let fresh = reopened(&mut past, root.path(), None, &stricter);
    assert_eq!(fresh.edit_mode(), Some(EditMode::AskBeforeEditing));
    assert_eq!(
        fresh.permission_after(past.edit_mode()),
        "Permission changed from Edit automatically to Ask before editing."
    );

    // Only a wider level is left, so nothing is allowed until the person chooses.
    let fresh = reopened(&mut past, root.path(), None, &[Level::FullAccess]);
    assert_eq!(fresh.edit_mode(), None);
    assert_eq!(
        fresh.permission_after(past.edit_mode()),
        "Permission unavailable. Choose one with /mode before the next preview."
    );
}
