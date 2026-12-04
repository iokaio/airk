// SPDX-License-Identifier: Apache-2.0
//! Review vectors for the proposed Workbench recording handoff.
use airk_ipc::workbench_recording::{Commitment, Frame};
use serde_json::{Value, json};
use std::{ffi::OsStr, path::Path};

const SCHEMA: &str = "airk.workbench.recording/1";
const HOST_GENERATION: &str = "11000000000000000000000000000001";
const INSTANCE: &str = "11000000000000000000000000000002";
const WINDOW: &str = "11000000000000000000000000000003";
const CHALLENGE: &str = "11000000000000000000000000000004";
const PROCESS_OWNER: &str = "11000000000000000000000000000005";
const SESSION: &str = "11000000000000000000000000000006";
const CLAIM_ID: &str = "11000000000000000000000000000007";
const CONVERSATION: &str = "11000000000000000000000000000008";
const CLICK: &str = "11000000000000000000000000000009";
const PACKET: &str = "1100000000000000000000000000000a";
const MEMBERSHIP: &str = "1100000000000000000000000000000b";

fn exchange(id: u32, request: Value, reply: Value) -> Value {
    let id = format!("{id:032x}");
    json!({
        "request":{"schema":SCHEMA,"id":id,"request":request},
        "reply":{"schema":SCHEMA,"id":id,"reply":reply}
    })
}

fn refused(code: &str) -> Value {
    json!({"refused":{"code":code,"retryable":false}})
}

#[test]
fn workbench_recording_proposal_vectors() {
    let claim = json!({
        "claim_id":CLAIM_ID,
        "conversation_id":CONVERSATION,
        "click_id":CLICK,
        "packet_id":PACKET,
        "packet_sha256":"a1".repeat(32),
        "read_scope_id":"b2".repeat(32),
        "commitment":{"transfer":{"claim_transfer_sha256":"c3".repeat(32)}}
    });
    let open = json!({"open":{
        "expected_instance":INSTANCE, "owner_generation":HOST_GENERATION,
        "launcher_pid":730, "launcher_creation_filetime":"134407533000000000"
    }});
    let authorize = json!({"workbench_recording_authorize":{
        "expected_instance":INSTANCE, "window_id":WINDOW, "lease":"d4".repeat(32),
        "owner_generation":HOST_GENERATION, "authorization":{"transfer":{"claim":claim}}
    }});
    let register = json!({"register_turn":{
        "challenge_id":CHALLENGE, "process_owner_id":PROCESS_OWNER, "claim":claim,
        "admitted":{"client":"claude_code","working_directory":"C:/fixture/source",
            "expected_vendor_session_id":null}
    }});
    let challenge = json!({"turn_challenge":{
        "challenge_id":CHALLENGE, "claim_id":CLAIM_ID,
        "conversation_id":CONVERSATION, "click_id":CLICK
    }});
    let check_hook = json!({"check_hook_membership":{
        "membership_id":MEMBERSHIP, "session_id":SESSION, "process_owner_id":PROCESS_OWNER,
        "child_id":null, "hook_pid":950, "hook_creation_filetime":"134407533100000000"
    }});
    let registered = json!({"turn_registered":{"session_id":SESSION}});
    let mut changed = register.clone();
    changed["register_turn"]["claim"]["commitment"]["transfer"]["claim_transfer_sha256"] =
        json!("fe".repeat(32));
    let mut future_host = exchange(16, open.clone(), refused("recording_protocol_unsupported"));
    future_host["request"]["schema"] = json!("airk.workbench.recording/2");

    let mut prepared = claim.clone();
    prepared["commitment"] = serde_json::to_value(Commitment::prepared(
        serde_json::from_value(json!(HOST_GENERATION)).unwrap(),
        serde_json::from_value(json!(CLAIM_ID)).unwrap(),
        serde_json::from_value(json!(PACKET)).unwrap(),
        serde_json::from_value(claim["packet_sha256"].clone()).unwrap(),
    ))
    .unwrap();
    let child = "1100000000000000000000000000000c";
    let child_process = "1100000000000000000000000000000d";
    let mut coordinator_register = register.clone();
    coordinator_register["register_turn"]["admitted"]["capture_child_policy"] = json!(true);
    let browser_open = json!({"open_browser_helper":{
        "expected_instance":INSTANCE,"owner_generation":HOST_GENERATION
    }});
    let mut browser_register = register.clone();
    browser_register["register_turn"]["claim"] = prepared.clone();
    browser_register["register_turn"]["admitted"]["capture_child_policy"] = json!(false);
    let observed = |activity| {
        serde_json::to_value(airk_ipc::workbench_recording::Request::ReportHostActivity {
            binding: airk_ipc::workbench_recording::HostActivityBinding {
                conversation_id: serde_json::from_value(json!(CONVERSATION)).unwrap(),
                click_id: serde_json::from_value(json!(CLICK)).unwrap(),
                process_owner_id: serde_json::from_value(json!(PROCESS_OWNER)).unwrap(),
                session_id: serde_json::from_value(json!(SESSION)).unwrap(),
            },
            observation: airk_ipc::workbench_recording::TimedHostActivity {
                observed_at_ms: 100,
                activity,
            },
        })
        .unwrap()
    };
    use airk_ipc::workbench_recording::HostActivity;
    let accepted = json!({"host_activity_accepted":{"capture":"outline"}});
    let frames = json!({
        "browser_helper_open":exchange(20,browser_open.clone(),json!({"opened":{}})),
        "browser_helper_unverified":exchange(21,browser_open,refused("recording_peer_unverified")),
        "browser_helper_register":exchange(22,browser_register.clone(),registered.clone()),
        "browser_helper_scope_revoked":exchange(23,browser_register.clone(),refused("recording_scope_stale")),
        "browser_helper_replay":exchange(24,browser_register,refused("recording_challenge_stale")),
        "prepared_staged":exchange(17,json!({"stage_prepared":{"claim":prepared}}),
            json!({"prepared_staged":{}})),
        "prepared_authorized":exchange(18,json!({"workbench_recording_authorize":{
            "expected_instance":INSTANCE,"window_id":WINDOW,"lease":"d4".repeat(32),
            "owner_generation":HOST_GENERATION,"authorization":{"prepared":{
                "conversation_id":CONVERSATION,"click_id":CLICK,"packet_id":PACKET,
                "packet_sha256":claim["packet_sha256"],"read_scope_id":claim["read_scope_id"]
            }}
        }}),json!({"authorized":{}})),
        "host_observed_launch":exchange(30,observed(HostActivity::Launch),accepted.clone()),
        "attributed_client_output":exchange(31,observed(HostActivity::ClientOutput{statement:None,truncated:false}),accepted.clone()),
        "host_observed_exit":exchange(32,observed(HostActivity::Exit{termination:airk_core::agent_assist::receipt::Termination::Exit{code:0}}),accepted),
        "host_open":exchange(1,open.clone(),json!({"opened":{}})),
        "issuer_authorize":exchange(2,authorize,json!({"authorized":{}})),
        "turn_challenge":exchange(3,challenge,json!({"challenge_received":{}})),
        "host_register":exchange(4,register.clone(),registered.clone()),
        "host_read":exchange(5,json!({"read_turn":{
            "conversation_id":CONVERSATION,"click_id":CLICK,"process_owner_id":PROCESS_OWNER
        }}),registered),
        "bind_parent":exchange(6,json!({"bind_participant":{
            "session_id":SESSION,"child_id":null,"client":"claude_code",
            "vendor_session_id":"vendor-session","vendor_turn_id":null,"vendor_child_id":null
        }}),json!({"participant_bound":{}})),
        "host_close":exchange(7,json!({"close_turn":{"session_id":SESSION}}),
            json!({"turn_closed":{}})),
        "member":exchange(8,check_hook.clone(),json!({"hook_membership":{"member":true}})),
        "foreign_job":exchange(9,check_hook,json!({"hook_membership":{"member":false}})),
        "replay":exchange(10,register.clone(),refused("recording_challenge_stale")),
        "wrong_host":exchange(11,register.clone(),refused("recording_peer_unverified")),
        "expired":exchange(12,register.clone(),refused("recording_challenge_expired")),
        "scope_replaced":exchange(13,register.clone(),refused("recording_scope_stale")),
        "changed_claim":exchange(14,changed,refused("recording_binding_mismatch")),
        "unsupported_host_image":exchange(15,open,refused("recording_image_unsupported")),
        "unsupported_protocol":future_host,
        "coordinator_register":exchange(17,coordinator_register,json!({"turn_registered":{
            "session_id":SESSION,"child_policy":{
                "settings_revision":"absent","initial_child_count":0,
                "child_limit":4,"caution_accepted_for":0
            }
        }})),
        "bind_separate_child":exchange(18,json!({"bind_child_participant":{
            "session_id":SESSION,"child_id":child,"process_owner_id":child_process,
            "client":"copilot","vendor_session_id":"child-vendor-session"
        }}),json!({"participant_bound":{}})),
        "close_separate_child":exchange(19,json!({"close_child":{
            "session_id":SESSION,"child_id":child,"process_owner_id":child_process
        }}),json!({"child_closed":{}})),
    });
    let cases = json!([
        {
            "name":"the registered native host reports the actual parent process and parsed output",
            "steps":["host_register","host_observed_launch","attributed_client_output","host_observed_exit","host_close"],
            "expect":{"host_witnesses":2,"client_stream_assertions":1,"outline_statement_text":null}
        },
        {
            "name":"verified browser helper records the exact confirmed Admin selection",
            "steps":["browser_helper_open","prepared_staged","service internally rechecks the exact Admin grant",
                "turn_challenge","browser_helper_register","browser_helper_replay"],
            "expect":{"registered":1,"replay_code":"recording_challenge_stale","http_recording_fields":0,"child_policy":null}
        },
        {
            "name":"foreign helper and revoked Admin selection refuse browser recording",
            "steps":["browser_helper_unverified","browser_helper_open","prepared_staged",
                "turn_challenge","retire the Admin grant","browser_helper_scope_revoked"],
            "expect":{"foreign_code":"recording_peer_unverified","revoked_code":"recording_scope_stale","registered":0}
        },
        {
            "name":"coordinator policy is captured once and child recording binds a distinct leaf",
            "steps":["coordinator_register","bind_parent","bind_separate_child","close_separate_child"],
            "expect":{"default_limit":4,"initial_child_count":0,"parent_closed_by_child_stop":false}
        },
        {
            "name":"authorized 1C send registers before input and closes with the turn",
            "steps":["host_open","issuer_authorize begins","turn_challenge",
                "issuer_authorize replies","private 1C claim transfer",
                "host consumes frozen claim and fixes receipt","host_register",
                "release vendor input","bind_parent","member","host_close"],
            "expect":{"registrations":1,"hook_appends":1,"live_turns_after_close":0}
        },
        {
            "name":"Prepared authorizes the host-minted claim without sending its ID to the issuer",
            "steps":["host_open","prepared_staged","prepared_authorized","turn_challenge",
                "host_register with the exact staged commitment"],
            "expect":{"registrations":1,"host_mints_claim_id":true}
        },
        {
            "name":"process exits before host membership qualification",
            "steps":["host_register","bind_parent","member challenge","hook process exits",
                "host returns member false"],
            "expect":{"internal_code":"recording_process_outside_job","hook_appends":0}
        },
        {
            "name":"replayed register cannot recover authority",
            "steps":["host_register with lost reply","replay on original pipe","host_read"],
            "expect":{"code":"recording_challenge_stale","registrations":1,
                "read_returns_original_session":true}
        },
        {
            "name":"another attested host cannot spend the challenge",
            "steps":["wrong_host from a different retained process","host_register on original pipe"],
            "expect":{"code":"recording_peer_unverified","foreign_registrations":0,
                "original_registration_succeeds":true}
        },
        {
            "name":"foreign Job member has the right vendor identifiers",
            "steps":["host_register","bind_parent","foreign_job from installed hook in another Job"],
            "expect":{"internal_code":"recording_process_outside_job","hook_appends":0,
                "ordinary_hook_reply":true}
        },
        {
            "name":"expired challenge after W4 and host renewal",
            "steps":["issue at clock ms 100","renew owner and W4","expired at clock ms 5100"],
            "expect":{"code":"recording_challenge_expired","registrations":0}
        },
        {
            "name":"replaced W4 generation with the same digest",
            "steps":["issuer_authorize","replace grant keeping digest","scope_replaced"],
            "expect":{"code":"recording_scope_stale","registrations":0}
        },
        {
            "name":"substituted claim spends only the original reservation",
            "steps":["issuer_authorize","changed_claim on bound host","replay exact original claim"],
            "expect":{"first_code":"recording_binding_mismatch",
                "second_code":"recording_challenge_stale","registrations":0}
        },
        {
            "name":"wrong installation image and unsupported private protocol",
            "steps":["unsupported_host_image","unsupported_protocol",
                "older service has no recording endpoint"],
            "expect":{"image_code":"recording_image_unsupported",
                "protocol_code":"recording_protocol_unsupported","fallback_sends":0,
                "registrations":0}
        },
        {
            "name":"mixed hook pairing without independently qualified image",
            "steps":["host_register","bind_parent","legacy receipt on existing hook route"],
            "expect":{"internal_code":"recording_image_unsupported","membership_checks":0,
                "hook_appends":0,"ordinary_hook_reply":true}
        },
        {
            "name":"observed membership reply cannot be used again",
            "steps":["host_register","bind_parent","member","replay member after acceptance"],
            "expect":{"hook_appends":1,"late_reply_consumed":false}
        }
    ]);
    for (name, frame) in frames.as_object().unwrap() {
        let req = &frame["request"];
        let reply = &frame["reply"];
        assert_eq!(req["id"], reply["id"], "{name}");
        assert_eq!(req["request"].as_object().unwrap().len(), 1, "{name}");
        assert_eq!(reply["reply"].as_object().unwrap().len(), 1, "{name}");
        assert_eq!(reply["schema"], SCHEMA, "{name}");
        assert!(
            serde_json::from_value::<Frame>(reply.clone()).is_ok(),
            "{name}"
        );
        assert_eq!(
            serde_json::from_value::<Frame>(req.clone()).is_ok(),
            name != "unsupported_protocol",
            "{name}"
        );
    }
    let document = json!({
        "schema":"airk.i1.workbench-recording-proposal-cases/1",
        "frames":frames,
        "cases":cases
    });
    let rendered = serde_json::to_string_pretty(&document).unwrap() + "\n";
    let retained = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/split/i1/workbench_recording_proposal.json");
    if std::env::var_os("AIRK_WRITE_WORKBENCH_RECORDING_PROPOSAL_CASES").as_deref()
        == Some(OsStr::new("1"))
    {
        std::fs::write(&retained, &rendered).unwrap();
    }
    let saved = std::fs::read_to_string(retained)
        .unwrap()
        .replace("\r\n", "\n");
    assert_eq!(serde_json::from_str::<Value>(&saved).unwrap(), document);
    assert_eq!(saved, rendered);
}
