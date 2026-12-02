// SPDX-License-Identifier: Apache-2.0
//! Independent semantic vectors for the draft. Emission exercises no runtime handler.
use super::*;
use airk_core::service_events::{
    workbench::{WorkbenchTrailReadOutcome, WorkbenchTrailReadRequest},
    workbench_lifecycle::WorkbenchTurnSnapshot,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{fs, path::Path};

const OWNER: &str = "01010101010101010101010101010101";
const CONVERSATION: &str = "02020202020202020202020202020202";
const CLICK: &str = "03030303030303030303030303030303";
const PROCESS: &str = "04040404040404040404040404040404";
const PERMISSION: &str = "05050505050505050505050505050505";
const CHILD: &str = "06060606060606060606060606060606";
const INDEX: &str = "idx_07070707070707070707070707070707";

fn turn_scope() -> Value {
    json!({"kind":"turn","conversation_id":CONVERSATION,"click_id":CLICK})
}

fn trail_scope() -> Value {
    json!({"kind":"trail","index_id":INDEX,"session_id":CONVERSATION})
}

fn subscribe(scope: Value) -> Value {
    json!({"workbench":{"scope":scope}})
}

fn resume(scope: Value, after: u32) -> Value {
    json!({"workbench":{"scope":scope,"cursor":token(after)}})
}

fn token(sequence: u32) -> String {
    format!("{sequence:032x}")
}

fn owner_event(sequence: u32, mut body: Value) -> Value {
    body["cursor"] = json!({
        "owner_id":OWNER,"conversation_id":CONVERSATION,"click_id":CLICK,"sequence":sequence
    });
    json!({"kind":"event","cursor":token(sequence),"event":{"kind":"owner","event":body}})
}

fn closed(reason: &str) -> [Value; 2] {
    [
        json!({"kind":"resync","reason":reason}),
        json!({"kind":"closing"}),
    ]
}

fn no_effects() -> Value {
    json!({"new_turns":0,"vendor_sends":0,"permission_relays":0,"child_starts":0,"vendor_resumes":0})
}

fn turn(phase: &str, terminal_kind: Option<&str>, stop_status: &str) -> Value {
    json!({
        "receipt": {
            "owner_id":OWNER,"conversation_id":CONVERSATION,"click_id":CLICK,"process_owner_id":PROCESS,
            "adapter_id":"claude","packet_id":"08080808080808080808080808080808",
            "packet_sha256":"aa".repeat(32),"intended_write_folder":"/fixture/work",
            "read_scope_id":"bb".repeat(32),"executable":"/fixture/bin/claude",
            "adapter_version":"fixture","destination":"fixture","effective_edit_mode":"ask_before_editing",
            "history":{"kind":"fresh"},"turn_kind":"work","allow_subagents":true,"child_limit":1,
        },
        "phase":phase,"vendor_session_id":"fixture-session","vendor_turn_id":"fixture-turn",
        "terminal_kind":terminal_kind,"uncertain_reason":null,"stop_status":stop_status,
    })
}

fn trail_event(token_number: u32, notice: &Value) -> Value {
    json!({"kind":"event","cursor":token(token_number),
        "event":{"kind":"trail","notice":notice}})
}

fn trail_read(notices: &[Value]) -> Value {
    let events: Vec<_> = notices
        .iter()
        .map(|notice| {
            json!({
                "cursor":{
                    "owner_id":OWNER,"index_id":INDEX,"session_id":CONVERSATION,
                    "scope_identity":"bb".repeat(32),"sequence":notice["sequence"]
                },
                "notice":notice
            })
        })
        .collect();
    let next_cursor = events.last().map(|event| &event["cursor"]);
    json!({"status":"trail_read","events":events,"next_cursor":next_cursor,"gap":false})
}

fn document() -> Value {
    let acknowledgement = owner_event(
        1,
        json!({
            "kind":"turn","turn":turn("acknowledged",None,"running")
        }),
    );
    let output = owner_event(
        2,
        json!({"kind":"output","text":"synthetic private output"}),
    );
    let permission = owner_event(
        3,
        json!({
            "kind":"permission_request","permission_id":PERMISSION,"child_id":CHILD,"action":"edit",
            "options":[{"choice_id":"deny","label":"Deny"}],
            "target_path":"/fixture/work/src/lib.rs","target_root":"/fixture/work","outside_write_root":false
        }),
    );
    let resolved = owner_event(
        4,
        json!({
            "kind":"permission_resolved","permission_id":PERMISSION,"resolution":"answered"
        }),
    );
    let child = owner_event(
        5,
        json!({
            "kind":"child","child":{
                "child_id":CHILD,"child_request_id":"09090909090909090909090909090909",
                "parent_click_id":CLICK,"parent_process_owner_id":PROCESS,
                "process_owner_id":"0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a","adapter_id":"claude",
                "phase":"terminal","terminal_kind":"completed","uncertain_reason":null,"stop_status":"stopped",
                "vendor_session_id":null,"vendor_turn_id":null
            }
        }),
    );
    let terminal = owner_event(
        6,
        json!({
            "kind":"turn","turn":turn("terminal",Some("completed"),"stopping")
        }),
    );
    let settled = owner_event(
        7,
        json!({
            "kind":"turn","turn":turn("terminal",Some("completed"),"stopped")
        }),
    );
    let checkpoint = json!({"kind":"checkpoint","cursor":token(7),
        "snapshot":{"kind":"turn","turn":turn("terminal",Some("completed"),"stopped")}});
    let statement = json!({
        "event_id":"0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b","index_id":INDEX,
        "session_id":CONVERSATION,"turn_id":null,"sequence":91,"status":"asserted",
        "observation_kind":"agent_statement"
    });
    let gap_notice = json!({
        "event_id":"0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c","index_id":INDEX,
        "session_id":CONVERSATION,"turn_id":CLICK,"sequence":94,"status":"observed",
        "observation_kind":"gap"
    });
    let trail = trail_event(8, &statement);
    let replacement_owner = "0e0e0e0e0e0e0e0e0e0e0e0e0e0e0e0e";
    let replacement_scope = "cc".repeat(32);
    let mut replacement_i2 = trail_read(std::slice::from_ref(&statement));
    replacement_i2["events"][0]["cursor"]["owner_id"] = json!(replacement_owner);
    replacement_i2["events"][0]["cursor"]["scope_identity"] = json!(replacement_scope);
    replacement_i2["next_cursor"] = replacement_i2["events"][0]["cursor"].clone();
    json!({
        "schema":"airk.workbench.event-delivery.cases/1",
        "limits":{"per_session":2,"service":16,"queued_lines":256,"queued_bytes":1048576,
            "cursor_positions_per_session":256,"native_page":32,"poll_ms":1000,"stream_seconds":120},
        "cases":[
            {"name":"slow_consumer_preserves_complete_ordered_lines",
                "input":{"request":subscribe(turn_scope()),"producer_sequences":[1,2],"reader_paused":true},
                "expected":{"lines":[acknowledgement,output],"producer_waits_for_reader":false,"effects":no_effects()}},
            {"name":"overflow_finishes_the_queued_prefix_then_discloses_loss",
                "input":{"request":subscribe(turn_scope()),"reader_paused":true,
                    "producer_lines":257,"encoded_bytes_per_line":100},
                "expected":{"delivered_prefix_count":256,"failed_line_has_cursor":false,
                    "lines":closed("overflow"),"effects":no_effects()}},
            {"name":"byte_overflow_applies_before_the_line_count_limit",
                "input":{"request":subscribe(turn_scope()),"queued_lines":16,
                    "queued_encoded_bytes":1048576,"next_encoded_line_bytes":16},
                "expected":{"delivered_prefix_count":16,"failed_line_has_cursor":false,
                    "lines":closed("overflow"),"effects":no_effects()}},
            {"name":"logout_purges_unemitted_private_lines_before_terminal_control",
                "input":{"request":subscribe(turn_scope()),"queued_sequences":[2,3],"logout":true,
                    "can_write_final_lines":true},
                "expected":{"discarded_count":2,"lines":closed("session_ended"),
                    "credential_reuse_http":{"status":401,"code":"admin_session_invalid"},
                    "effects":no_effects()}},
            {"name":"service_replacement_ends_old_delivery_and_refuses_old_page",
                "input":{"request":resume(turn_scope(),2),"service_generation_changed":true,
                    "old_stream_can_write_final_lines":true},
                "expected":{"lines":closed("service_restarted"),
                    "credential_reuse_http":{"status":401,"code":"admin_session_invalid"},
                    "old_owner_terminal_inferred":false,"effects":no_effects()}},
            {"name":"reconnect_at_last_complete_cursor_only_observes",
                "input":{"request":resume(turn_scope(),2),"interrupted_sequence":3,
                    "same_live_page":true,"retained_sequences":[3,4,5,6,7]},
                "expected":{"lines":[permission,resolved,child,terminal,settled],
                    "terminal_turn_closed_stream":false,"effects":no_effects()}},
            {"name":"retained_gap_remains_visible_after_current_checkpoint",
                "input":{"request":resume(turn_scope(),2),"oldest_retained_sequence":7,
                    "current_request":{"workbench":{"scope":turn_scope(),"start_at":"current"}}},
                "expected":{"lines":closed("native_gap"),"current_lines":[checkpoint],
                    "i2_turn_read":{"status":"turn_read","turn":turn("terminal",Some("completed"),"stopped"),
                        "events":[],"next_cursor":null,"gap":true},
                    "retain_gap_indicator":true,"effects":no_effects()}},
            {"name":"foreign_cursor_has_the_same_refusal_as_evicted",
                "input":{"request":resume(turn_scope(),2),
                    "cursor_ownership":["other_page","other_scope","evicted"]},
                "expected":{"lines":closed("cursor_unavailable"),"effects":no_effects()}},
            {"name":"admitted_committed_trail_notice_keeps_only_reference_metadata",
                "input":{"request":subscribe(trail_scope()),"committed":true,
                    "private_values":["synthetic private output","synthetic permission answer"]},
                "expected":{"lines":[trail],"i2":trail_read(std::slice::from_ref(&statement)),
                    "effects":no_effects()}},
            {"name":"known_sequence_hole_and_1d_gap_row_stay_in_the_admitted_trail",
                "input":{"request":subscribe(trail_scope()),
                    "native":{"retained_range_complete":true,"known_sequence_hole":[92,93],
                        "rows":[statement,gap_notice],
                        "row_gaps":[{"sequence":94,"kind":"stream_interrupted","count":null}]}},
                "expected":{"lines":[trail,trail_event(9,&gap_notice)],
                    "i2":trail_read(&[statement.clone(),gap_notice.clone()]),"effects":no_effects()}},
            {"name":"out_of_root_trail_row_is_suppressed_before_projection",
                "input":{"request":subscribe(trail_scope()),
                    "native":{"retained_range_complete":true,"rows":[
                        {"sequence":92,"event_id":"0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d",
                            "source_root_admitted":false,"source_relative_path":"private/outside.rs"}
                    ]}},
                "expected":{"lines":[],"i2":trail_read(&[]),"cursor_issued_for_row":false,
                    "effects":no_effects()}},
            {"name":"replacement_grant_reads_durable_trail_without_inheriting_the_turn",
                "input":{"request":subscribe(trail_scope()),
                    "new_grant":{"owner_id":replacement_owner,"scope_identity":replacement_scope},
                    "native":{"old_turn_buffer_available":false,"durable_rows":[statement]},
                    "old_owner_request":resume(turn_scope(),2)},
                "expected":{"lines":[trail_event(10,&statement)],
                    "i2":replacement_i2,
                    "old_owner_http":{"status":401,"code":"admin_session_invalid"},
                    "old_turn_events":[],"effects":no_effects()}}
        ],
        "bootstrap":{
            "prepare":{"kind":"prepare"},
            "prepared":{"kind":"prepared","bootstrap":"A".repeat(43),"expires_in_ms":30000},
            "bind":{"kind":"bind","bootstrap":"A".repeat(43)},
            "bound":{"kind":"bound","page_credential":"Q".repeat(43),"owner_id":OWNER,"lease_ms":30000},
            "header":"x-airk-workbench-page",
            "path":"/admin/api/v1/workbench/bootstrap",
            "synthetic_secrets_in_urls_or_logs":false,
            "second_redemption_http":{"status":401,"code":"admin_session_invalid"},
            "effects":no_effects()
        },
        "renewal":{
            "path":"/admin/api/v1/workbench/renew",
            "request":{"schema":"airk.workbench.page-renew/1"},
            "result":{"schema":"airk.workbench.page-renew/1","owner_id":OWNER,"lease_ms":30000},
            "invalid_bodies":[
                {"id":OWNER,"request":{"renew_owner":{}}},
                {"schema":"airk.workbench.page-renew/1","window_lease":OWNER},
                {"schema":"airk.workbench.page-renew/2"}
            ],
            "w1_in_place_of_page_proof":{"status":401,"code":"admin_session_invalid"},
            "renews_admin_idle":false,"renews_another_owner":false,
            "event_read_renews_page":false,"effects":no_effects()
        }
    })
}

fn roundtrip<T: DeserializeOwned + Serialize>(value: &Value) {
    let parsed: T = serde_json::from_value(value.clone()).expect("draft wire parses");
    assert_eq!(&serde_json::to_value(parsed).unwrap(), value);
}

#[test]
fn emit_workbench_event_semantic_cases() {
    let cases = document();
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/split/i3/workbench_event_cases.json");
    if std::env::var_os("AIRK_WRITE_WORKBENCH_EVENT_CASES").as_deref()
        == Some(std::ffi::OsStr::new("1"))
    {
        fs::write(
            &file,
            format!("{}\n", serde_json::to_string_pretty(&cases).unwrap()),
        )
        .unwrap();
    }
    let retained: Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    assert_eq!(retained, cases, "Workbench event semantic fixture drift");
    use crate::admin_contract::{
        EVENT_POLL_MS, MAX_STREAMS, MAX_STREAMS_PER_SESSION, NATIVE_EVENT_PAGE_LIMIT,
        STREAM_BUFFER_BYTES, STREAM_BUFFER_EVENTS, STREAM_SECONDS,
    };
    assert_eq!(
        retained["limits"],
        json!({
            "per_session": MAX_STREAMS_PER_SESSION,
            "service": MAX_STREAMS,
            "queued_lines": STREAM_BUFFER_EVENTS,
            "queued_bytes": STREAM_BUFFER_BYTES,
            "cursor_positions_per_session": STREAM_BUFFER_EVENTS,
            "native_page": NATIVE_EVENT_PAGE_LIMIT,
            "poll_ms": EVENT_POLL_MS,
            "stream_seconds": STREAM_SECONDS,
        }),
    );
    for case in retained["cases"].as_array().unwrap() {
        let input = &case["input"];
        let expected = &case["expected"];
        roundtrip::<WorkbenchEventStreamRequest>(&input["request"]);
        let encoded = serde_json::to_vec(&input["request"]).unwrap();
        assert!(matches!(
            decode_event_stream_request(&encoded).unwrap(),
            AdminEventStreamRequest::Workbench(_)
        ));
        if let Some(request) = input.get("current_request") {
            roundtrip::<WorkbenchEventStreamRequest>(request);
        }
        for line in expected["lines"]
            .as_array()
            .unwrap()
            .iter()
            .chain(expected["current_lines"].as_array().into_iter().flatten())
        {
            roundtrip::<WorkbenchStreamLine>(line);
        }
        if let Some(outcome) = expected.get("i2") {
            roundtrip::<WorkbenchTrailReadOutcome>(outcome);
            let i2_notices: Vec<_> = outcome["events"]
                .as_array()
                .unwrap()
                .iter()
                .map(|event| &event["notice"])
                .collect();
            let i3_notices: Vec<_> = expected["lines"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|line| line.pointer("/event/notice"))
                .collect();
            assert_eq!(i2_notices, i3_notices);
        }
        if let Some(i2) = expected.get("i2_turn_read") {
            assert_eq!(i2["turn"], expected["current_lines"][0]["snapshot"]["turn"]);
            roundtrip::<WorkbenchTurnSnapshot>(&i2["turn"]);
        }
    }
    roundtrip::<WorkbenchTrailReadRequest>(&json!({"index_id":INDEX,"session_id":CONVERSATION}));
    let bootstrap = &retained["bootstrap"];
    roundtrip::<WorkbenchPageBootstrapRequest>(&bootstrap["prepare"]);
    roundtrip::<WorkbenchPageBootstrapRequest>(&bootstrap["bind"]);
    roundtrip::<WorkbenchPageBootstrapResult>(&bootstrap["prepared"]);
    roundtrip::<WorkbenchPageBootstrapResult>(&bootstrap["bound"]);
    assert_eq!(bootstrap["header"], WORKBENCH_PAGE_HEADER);
    assert_eq!(bootstrap["path"], WORKBENCH_PAGE_BOOTSTRAP_PATH);
    assert_eq!(bootstrap["bound"]["lease_ms"], WORKBENCH_PAGE_LEASE_MS);
    let renewal = &retained["renewal"];
    assert_eq!(renewal["path"], WORKBENCH_PAGE_RENEW_PATH);
    assert_eq!(renewal["result"]["lease_ms"], WORKBENCH_PAGE_LEASE_MS);
    roundtrip::<WorkbenchPageRenewRequest>(&renewal["request"]);
    roundtrip::<WorkbenchPageRenewResult>(&renewal["result"]);
    for invalid in renewal["invalid_bodies"].as_array().unwrap() {
        assert!(serde_json::from_value::<WorkbenchPageRenewRequest>(invalid.clone()).is_err());
    }
}

#[test]
fn draft_event_requests_refuse_cross_plane_and_secret_fields() {
    for value in [
        json!({"cursor":token(1)}),
        json!({"workbench":{"scope":turn_scope()},"cursor":token(1)}),
        json!({"workbench":{"scope":turn_scope(),"permission_answer":"deny"}}),
        json!({"workbench":{"scope":turn_scope(),"page_credential":"synthetic"}}),
        json!({"workbench":{"scope":trail_scope(),"cursor":"not-a-cursor"}}),
    ] {
        assert!(serde_json::from_value::<WorkbenchEventStreamRequest>(value).is_err());
    }
    for legacy in [
        json!({}),
        json!({"cursor":token(1)}),
        json!({"cursor":null}),
    ] {
        assert!(matches!(
            decode_event_stream_request(&serde_json::to_vec(&legacy).unwrap()).unwrap(),
            AdminEventStreamRequest::Management(_)
        ));
    }
    for invalid in [
        json!({"workbench":{"scope":turn_scope(),"cursor":token(1),"start_at":"current"}}),
        json!({"workbench":{"scope":turn_scope(),"cursor":null,"start_at":"current"}}),
        json!({"workbench":{"scope":turn_scope()},"cursor":token(1)}),
    ] {
        assert_eq!(
            decode_event_stream_request(&serde_json::to_vec(&invalid).unwrap()),
            Err(AdminCode::AdminMalformedRequest)
        );
    }
    let forged = json!({"kind":"bind","bootstrap":"synthetic","owner_id":OWNER});
    assert!(serde_json::from_value::<WorkbenchPageBootstrapRequest>(forged).is_err());
    let mut leaked = owner_event(
        4,
        json!({
            "kind":"permission_resolved","permission_id":PERMISSION,"resolution":"answered"
        }),
    );
    leaked["event"]["event"]["choice_id"] = json!("synthetic private answer");
    assert!(serde_json::from_value::<WorkbenchStreamLine>(leaked).is_err());
    let mut missing_nullable = turn("terminal", Some("completed"), "stopped");
    missing_nullable
        .as_object_mut()
        .unwrap()
        .remove("uncertain_reason");
    let invalid = owner_event(6, json!({"kind":"turn","turn":missing_nullable}));
    assert!(serde_json::from_value::<WorkbenchStreamLine>(invalid).is_err());
}

#[test]
fn receipt_digests_use_the_canonical_sha256_wire_shape() {
    let snapshot = turn("terminal", Some("completed"), "stopped");
    roundtrip::<WorkbenchTurnSnapshot>(&snapshot);
    let schema = crate::admin_contract::schema_document();
    for field in ["packet_sha256", "read_scope_id"] {
        let property = &schema["$defs"]["WorkbenchTurnReceipt"]["properties"][field];
        assert_eq!(property["type"], "string");
        assert_eq!(property["pattern"], "^[0-9a-f]{64}$");
        for malformed in ["a".repeat(32), "A".repeat(64)] {
            let mut invalid = snapshot.clone();
            invalid["receipt"][field] = json!(malformed);
            assert!(serde_json::from_value::<WorkbenchTurnSnapshot>(invalid).is_err());
        }
    }
}
