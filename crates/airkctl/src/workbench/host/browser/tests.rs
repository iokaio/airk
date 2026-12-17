// SPDX-License-Identifier: Apache-2.0
//! Browser admission reaches the recording relay before launching either agent.
use super::{Host, drive};
use crate::workbench::{
    HELP_CHAT_SKILL, acp,
    host::{Launch, OwnerChannel, Prepared, RequestFrame, TurnKey},
    recording::Recorder,
};
use airk_core::{
    agent_assist::settings::workbench_permissions::{AgentPermissionPolicy, PermissionLevel},
    combined_reads::SelectedScopeObservation,
    identity::{Incarnation, Sha256Digest},
    workbench::ConversationScope,
    workbench_packet::{TurnDraft, TurnOutcome, VisibleSkill, freeze_turn},
};
use airk_ipc::workbench_recording::{Claim, Commitment};
use serde_json::{Value, json};
use std::{collections::BTreeMap, time::Instant};

fn id(byte: u8) -> Incarnation {
    Incarnation::from_bytes([byte; 16])
}

fn prepared((_, click): TurnKey) -> Prepared {
    let help = click == id(3);
    let scope: SelectedScopeObservation = serde_json::from_value(json!({
        "project_ids":["prj_11111111111111111111111111111111"],
        "index_ids": ["idx_22222222222222222222222222222222"],
        "selection":{"owner":"admin","scope_identity":Sha256Digest::from_bytes([3; 32]),"catalog_revision":1},
        "member_availability":"report","identity":Sha256Digest::from_bytes([4; 32]),
    }))
    .unwrap();
    let cwd = std::env::temp_dir().canonicalize().unwrap();
    let conversation =
        ConversationScope::capture(scope.clone(), cwd.to_str().unwrap().into()).unwrap();
    let draft = TurnDraft {
        revision: id(1),
        read_scope_id: conversation.read_scope_id(),
        destination: "Fixture account".into(),
        prompt: "Where is the retry limit?".into(),
        history: Vec::new(),
        skill: help.then(|| VisibleSkill {
            name: HELP_CHAT_SKILL.into(),
            text: "Read release Help.".into(),
        }),
        context_enabled: false,
        attachment_budget_bytes: None,
        evidence: Vec::new(),
    };
    let TurnOutcome::Ready { request, .. } = freeze_turn(&draft, id(1), id(4)).outcome else {
        panic!("account fixture must freeze");
    };
    Prepared {
        // The test stops at admission. No executable is launched.
        launch: Launch {
            executable: cwd.join("inert-agent"),
            cwd,
            environment: BTreeMap::from([("ANTHROPIC_API_KEY".into(), "inert-fixture-key".into())]),
            content: Vec::new(),
            require_account: true,
            acp: (!help).then_some(acp::Client::Copilot),
            codex: false,
            fixture_args: None,
            canary: None,
        },
        confirmed: *request,
        conversation,
        current_scope: scope,
        origins: Vec::new(),
        adapter_version: "fixture/1".into(),
        destination: "Fixture account".into(),
    }
}

fn frame(body: Value) -> RequestFrame {
    serde_json::from_str(&json!({"id":id(5),"request":body}).to_string()).unwrap()
}

async fn account_turn(click: Incarnation, adapter: &str, mode: &str, kind: &str) {
    let key = (id(1), click);
    let packet = prepared(key).confirmed;
    let (recorder, worker) = Recorder::evidence_fixture();
    let mut host =
        Host::with_channel(OwnerChannel::BrowserHelper, &|key| Ok(prepared(key))).unwrap();
    host.recording = Ok(Some(recorder));
    host.help_root = Some(std::env::temp_dir());
    host.permission_reader = |_, query| {
        Ok(AgentPermissionPolicy {
            agent: query.agent,
            settings_revision: "fixture".into(),
            saved_level: Some(PermissionLevel::AskBeforeEditing),
            full_access_acknowledged: false,
        }
        .review(query.draft, &[PermissionLevel::AskBeforeEditing]))
    };
    let hello = frame(json!({"hello":{"protocol":1,"owner_kind":"browser_page"}}));
    assert_eq!(
        host.request(hello, Instant::now()).unwrap()["status"],
        "hello"
    );
    let claim = Claim {
        claim_id: id(6),
        conversation_id: key.0.try_into().unwrap(),
        click_id: key.1.try_into().unwrap(),
        packet_id: packet.packet_id(),
        packet_sha256: packet.packet_sha256(),
        read_scope_id: packet.read_scope_id(),
        commitment: Commitment::prepared(
            host.owner_id,
            id(6),
            packet.packet_id(),
            packet.packet_sha256(),
        ),
    };
    host.recording_claims.insert(key, Ok(claim));
    let send = frame(json!({"send":{
        "conversation_id":key.0,"click_id":key.1,"packet":packet,"adapter_id":adapter,
        "history":{"kind":"fresh"},"turn_kind":kind,"edit_mode":mode,"allow_subagents":false,
    }}));
    let (host, response) = drive(host, move |host| host.request(send, Instant::now()))
        .await
        .unwrap();
    let response = response.unwrap();
    assert_eq!(
        response["turn"]["receipt"]["adapter_id"], adapter,
        "{response}"
    );
    assert!(host.turns[&key].evidence.is_some());
    assert_eq!(host.turns[&key].help.is_some(), adapter == "claude");
    drop(host);
    assert_eq!(worker.join().unwrap(), (1, 1));
}

#[tokio::test(flavor = "current_thread")]
async fn browser_copilot_send_prepares_account_evidence() {
    account_turn(id(2), "copilot", "ask_before_editing", "work").await;
}

#[tokio::test(flavor = "current_thread")]
async fn browser_help_chat_send_prepares_account_evidence() {
    account_turn(id(3), "claude", "read_only", "read_only").await;
}
