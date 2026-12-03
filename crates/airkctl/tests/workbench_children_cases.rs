// SPDX-License-Identifier: Apache-2.0
use airk_core::{
    identity::Incarnation, service_events::workbench_lifecycle::WorkbenchChildSnapshot,
};
use airkctl::contract::{
    MAX_INVOKE_DEADLINE_MS, MAX_INVOKE_STDIN_BYTES,
    workbench_agent::{
        ChildDisplayState, WORKBENCH_AGENT_PROTOCOL, WorkbenchAgentReplyFrame,
        WorkbenchAgentRequest, WorkbenchAgentRequestFrame,
    },
};
use serde_json::{Value, json};
use std::{fs, path::Path};

fn id(byte: u8) -> Incarnation {
    Incarnation::from_bytes([byte; 16])
}

fn frame(request: Value) -> Value {
    json!({"protocol":1,"id":id(1),"request":request})
}

fn child() -> Value {
    json!({
        "child_id":id(2),"child_request_id":id(3),"parent_click_id":id(4),
        "parent_process_owner_id":id(5),"process_owner_id":id(6),
        "adapter_id":"copilot","phase":"streaming","stop_status":"running",
        "vendor_session_id":null,"vendor_turn_id":null,
        "terminal_kind":null,"uncertain_reason":null,
    })
}

fn cases() -> Value {
    let cursor = json!({
        "owner_id":id(7),"conversation_id":id(8),"click_id":id(4),
        "parent_process_owner_id":id(5),"child_id":id(2),"sequence":2,
    });
    let child = child();
    let mut stopped = child.clone();
    stopped["phase"] = json!("terminal");
    stopped["stop_status"] = json!("stopped");
    stopped["terminal_kind"] = json!("cancelled");
    let observations = [
        (
            "start",
            json!({"start":{"adapter_id":"copilot","child_request_id":id(3),"prompt":"Read the shared fixture"}}),
            json!({"status":"child","child":child}),
        ),
        (
            "send",
            json!({"send":{"child_id":id(2),"message_id":id(12),"message":"next\r\nline"}}),
            json!({"status":"child","child":child}),
        ),
        (
            "read_gap",
            json!({"read":{"child_id":id(2)}}),
            json!({"status":"child_read","child":child,"events":[
                {"kind":"output","cursor":cursor,"text":"fixture output"}
            ],"next_cursor":cursor,"gap":true}),
        ),
        (
            "wait_expired",
            json!({"wait":{"child_id":id(2),"deadline_ms":1000,"cursor":cursor}}),
            json!({"status":"child_read","child":child,"events":[],"next_cursor":null,"gap":false}),
        ),
        (
            "stop",
            json!({"stop":{"child_id":id(2)}}),
            json!({"status":"child","child":stopped}),
        ),
        (
            "list",
            json!({"list":{}}),
            json!({"status":"children","children":[stopped]}),
        ),
    ];
    json!({
        "accepted": observations.map(|(name, request, outcome)|json!({
            "name":name,"request":frame(request),
            "reply":{"protocol":1,"id":id(1),"outcome":outcome}
        })),
        "rejected": [
            {"name":"human_decision","request":frame(json!({"decide_permission":{
               "child_id":id(2),"permission_id":id(12),"choice_id":"allow"}}))},
            {"name":"caller_limit","request":frame(json!({"list":{"child_limit":5}}))},
            {"name":"caller_root","request":frame(json!({"read":{"child_id":id(2),"root":"other"}}))},
            {"name":"caller_scope","request":frame(json!({"start":{
                "adapter_id":"copilot","child_request_id":id(3),"prompt":"test","read_scope_id":"other"}}))},
            {"name":"caller_destination","request":frame(json!({"start":{
                "adapter_id":"copilot","child_request_id":id(3),"prompt":"test","destination":"other"}}))},
            {"name":"caller_budget","request":frame(json!({"start":{
                "adapter_id":"copilot","child_request_id":id(3),"prompt":"test","attachment_budget_bytes":1}}))},
            {"name":"caller_packet","request":frame(json!({"start":{
                "adapter_id":"copilot","child_request_id":id(3),"prompt":"test","packet":{"attachment_utf8":[1]}}}))},
        ]
    })
}

#[test]
fn coordinator_frames_are_closed_and_match_retained_semantics() {
    let cases = cases();
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/split/i2/workbench_lifecycle/child-supervision-wire.json");
    if std::env::var("AIRK_WRITE_WORKBENCH_CHILD_CASES").as_deref() == Ok("1") {
        fs::write(
            &path,
            format!("{}\n", serde_json::to_string_pretty(&cases).unwrap()),
        )
        .unwrap();
    }
    let retained: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(retained, cases);
    for case in cases["accepted"].as_array().unwrap() {
        let request: WorkbenchAgentRequestFrame =
            serde_json::from_value(case["request"].clone()).unwrap();
        request.validate().unwrap();
        assert_eq!(serde_json::to_value(request).unwrap(), case["request"]);
        let reply: WorkbenchAgentReplyFrame =
            serde_json::from_value(case["reply"].clone()).unwrap();
        assert_eq!(serde_json::to_value(reply).unwrap(), case["reply"]);
    }
    for case in cases["rejected"].as_array().unwrap() {
        assert!(
            serde_json::from_value::<WorkbenchAgentRequestFrame>(case["request"].clone()).is_err()
        );
    }
}

#[test]
fn coordinator_enforces_frame_and_observation_limits() {
    let mut request = WorkbenchAgentRequestFrame {
        protocol: WORKBENCH_AGENT_PROTOCOL,
        id: id(1),
        request: WorkbenchAgentRequest::Wait {
            child_id: id(2),
            deadline_ms: MAX_INVOKE_DEADLINE_MS,
            cursor: None,
        },
    };
    assert_eq!(request.validate(), Ok(()));
    for deadline_ms in [0, MAX_INVOKE_DEADLINE_MS + 1] {
        request.request = WorkbenchAgentRequest::Wait {
            child_id: id(2),
            deadline_ms,
            cursor: None,
        };
        assert_eq!(request.validate(), Err("workbench_invalid_request"));
    }
    request.request = WorkbenchAgentRequest::Send {
        child_id: id(2),
        message_id: id(3),
        message: "é".repeat(MAX_INVOKE_STDIN_BYTES / 2 + 1),
    };
    assert_eq!(request.validate(), Err("workbench_invalid_request"));
    request.protocol += 1;
    assert_eq!(request.validate(), Err("workbench_protocol_mismatch"));

    let mut cursor = cases()["accepted"][3]["request"]["request"]["wait"]["cursor"].clone();
    cursor["sequence"] = json!(0);
    for invalid in [
        json!({"start":{"adapter_id":"copilot","child_request_id":id(0),"prompt":"test"}}),
        json!({"start":{"adapter_id":"Copilot / shell","child_request_id":id(2),"prompt":"test"}}),
        json!({"start":{"adapter_id":"copilot","child_request_id":id(2),"prompt":" "}}),
        json!({"read":{"child_id":id(2),"cursor":cursor}}),
        json!({"stop":{"child_id":id(0)}}),
    ] {
        let request: WorkbenchAgentRequestFrame = serde_json::from_value(frame(invalid)).unwrap();
        assert_eq!(request.validate(), Err("workbench_invalid_request"));
    }
    let mut zero_frame = frame(json!({"list":{}}));
    zero_frame["id"] = json!(id(0));
    let zero: WorkbenchAgentRequestFrame = serde_json::from_value(zero_frame).unwrap();
    assert_eq!(zero.validate(), Err("workbench_invalid_request"));

    let mut reply = cases()["accepted"][3]["reply"].clone();
    reply["outcome"]
        .as_object_mut()
        .unwrap()
        .remove("next_cursor");
    assert!(serde_json::from_value::<WorkbenchAgentReplyFrame>(reply).is_err());
}

#[test]
fn child_display_preserves_new_work_approvals_and_terminal_outcomes() {
    for (phase, terminal, expected) in [
        ("admitted", None, ChildDisplayState::Working),
        ("streaming", None, ChildDisplayState::Working),
        ("waiting_for_approval", None, ChildDisplayState::NeedsYou),
        ("terminal", Some("completed"), ChildDisplayState::Done),
        ("terminal", Some("failed"), ChildDisplayState::Blocked),
        ("terminal", Some("cancelled"), ChildDisplayState::Idle),
        ("uncertain", None, ChildDisplayState::Blocked),
    ] {
        let mut row = child();
        row["phase"] = json!(phase);
        row["terminal_kind"] = json!(terminal);
        let snapshot: WorkbenchChildSnapshot = serde_json::from_value(row).unwrap();
        assert_eq!(ChildDisplayState::for_child(&snapshot), expected);
    }
}
