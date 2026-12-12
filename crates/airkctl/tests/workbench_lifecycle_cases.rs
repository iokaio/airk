// SPDX-License-Identifier: Apache-2.0
//! Emit independently specified Workbench lifecycle contract vectors.
use serde_json::{Value, json};
use std::{collections::BTreeSet, ffi::OsStr, path::Path};

struct Case {
    name: &'static str,
    steps: &'static [&'static str],
    expect: &'static [&'static str],
}

const CASES: &[Case] = &[
    Case {
        name: "picker observes billing only on explicit requests",
        steps: &[
            r#"{"open_host":true,"hello":true,"renew":true}"#,
            r#"{"open_picker":true}"#,
            r#"{"preview":true}"#,
            r#"{"refresh_picker":true}"#,
        ],
        expect: &[
            r#"{"vendor_status_processes":0}"#,
            r#"{"claude":["--safe-mode","auth","status","--json"],"codex":["login","status"],"copilot":null,"grok":null,"agy":null,"stdin":"closed"}"#,
            r#"{"additional_status_processes":0,"model_prompts":0}"#,
            r#"{"uses_current_observation":true,"billing_label":"OpenAI API key"}"#,
        ],
    },
    Case {
        name: "Codex confirms mode and streams the frozen input after the account and thread witness",
        steps: &[
            r#"{"adapter":"codex","rpc":"initialize","profile":"normal"}"#,
            r#"{"rpc":"initialized"}"#,
            r#"{"rpc":"account/read","refreshToken":false,"account_type":"chatgpt"}"#,
            r#"{"rpc":"thread/start","sandbox":"read-only","approvalPolicy":"on-request","approvalsReviewer":"user"}"#,
            r#"{"rpc":"turn/start","input":["prompt","exact_frozen_attachment"]}"#,
            r#"{"observe":"turn/started","threadId":"thread-a","turnId":"turn-a"}"#,
            r#"{"observe":"item/agentMessage/delta","turnId":"turn-a"}"#,
        ],
        expect: &[
            r#"{"vendor_send_count":1,"thread_identity":"thread-a","turn_identity":"turn-a","frozen_attachment_unchanged":true}"#,
        ],
    },
    Case {
        name: "Codex denies an outside target and interrupts before draining",
        steps: &[
            r#"{"observe":"item/started","item":"outside-edit","type":"fileChange"}"#,
            r#"{"observe":"item/fileChange/requestApproval","request_id":27,"item":"outside-edit","turnId":"turn-a"}"#,
            r#"{"answer":"allow","owner":"page_a"}"#,
            r#"{"answer":"deny","owner":"page_a"}"#,
            r#"{"stop":"click_a","owner":"page_a"}"#,
            r#"{"rpc":"turn/interrupt","threadId":"thread-a","turnId":"turn-a"}"#,
            r#"{"observe":"turn/completed","status":"interrupted"}"#,
            r#"{"observe":"job_drained","click":"click_a"}"#,
        ],
        expect: &[
            r#"{"refused":"workbench_permission_choice_refused","retryable":false}"#,
            r#"{"vendor_reply":{"id":27,"result":{"decision":"decline"}},"vendor_reply_count":1}"#,
            r#"{"terminal_kind":"cancelled","stop_status":"stopped","descendants_remaining":0}"#,
        ],
    },
    Case {
        name: "Codex stale import lease refuses before turn dispatch",
        steps: &[
            r#"{"adapter":"codex","rpc":"initialize","profile":"normal"}"#,
            r#"{"observe":"local_import_wait","status":"running","profile_mutated_by_host":false}"#,
            r#"{"observe":"startup_deadline_or_app_server_exit"}"#,
        ],
        expect: &[
            r#"{"refused":"workbench_codex_import_timeout","retryable":false,"vendor_send_count":0}"#,
        ],
    },
    Case {
        name: "signed-out adapter stays unavailable and cannot Send",
        steps: &[
            r#"{"observe":"account_status","adapter":"codex","signed_in":false}"#,
            r#"{"send":"click_a","adapter":"codex"}"#,
        ],
        expect: &[
            r#"{"available":false,"edit_modes":[],"status_label":"Not signed in. Run `codex login`."}"#,
            r#"{"refused":"workbench_client_not_signed_in","retryable":false,"vendor_send_count":0}"#,
        ],
    },
    Case {
        name: "one click with separate vendor identities",
        steps: &[
            r#"{"send":"click_a","owner":"page_a","conversation":"conv_a","packet":"frozen_a"}"#,
            r#"{"observe":"vendor_session","value":"claude-session-A"}"#,
            r#"{"observe":"vendor_ack","turn":"claude-turn-X"}"#,
            r#"{"observe":"output","text":"canary"}"#,
            r#"{"observe":"vendor_completed"}"#,
            r#"{"observe":"job_drained"}"#,
        ],
        expect: &[
            r#"{"phase_path":["admitted","acknowledged","streaming","terminal"]}"#,
            r#"{"receipt_count":1,"vendor_send_count":1,"receipt_precedes_send":true}"#,
            r#"{"vendor_session_id":"claude-session-A","vendor_turn_id":"claude-turn-X"}"#,
            r#"{"terminal_kind":"completed","stop_status":"stopped"}"#,
        ],
    },
    Case {
        name: "stop isolates two simultaneous windows",
        steps: &[
            r#"{"pair":"page_a","kind":"browser_page","click":"click_a","fake_children":2}"#,
            r#"{"pair":"panel_b","kind":"vscode_panel","click":"click_b","fake_children":1}"#,
            r#"{"observe":"streaming","click":["click_a","click_b"]}"#,
            r#"{"stop":"click_a","owner":"page_a"}"#,
            r#"{"observe":"job_drained","click":"click_a"}"#,
            r#"{"observe":"output","click":"click_b","text":"still streaming"}"#,
        ],
        expect: &[
            r#"{"click":"click_a","descendants_remaining":0,"stop_status":"stopped"}"#,
            r#"{"click":"click_b","phase":"streaming","output":"still streaming","stop_status":"running"}"#,
            r#"{"owner_ids_distinct":true,"native_jobs_distinct":true}"#,
        ],
    },
    Case {
        name: "sudden native owner exit with open pipes",
        steps: &[
            r#"{"pair":"page_a","kind":"browser_page","click":"click_a","fake_children":2}"#,
            r#"{"observe":"launcher_exit","owner":"page_a","writer_pipe_still_open":true}"#,
            r#"{"observe":"job_drained","click":"click_a"}"#,
        ],
        expect: &[
            r#"{"owner":"page_a","lease_active":false,"new_admissions":0}"#,
            r#"{"click":"click_a","process_owners_remaining":0,"descendants_remaining":0}"#,
        ],
    },
    Case {
        name: "lost acknowledgement, replay read and duplicate click",
        steps: &[
            r#"{"send":"click_a","owner":"page_a","conversation":"conv_a","packet":"frozen_a","request":"req_1"}"#,
            r#"{"observe":"input_fenced","reply_delivered":false,"vendor_ack":false}"#,
            r#"{"observe":"read_subscriber_disconnected","owner":"page_a"}"#,
            r#"{"observe":"vendor_transport_lost_before_ack"}"#,
            r#"{"read":"click_a","owner":"page_a","request":"req_2"}"#,
            r#"{"send":"click_a","owner":"page_a","conversation":"conv_a","packet":"frozen_a","request":"req_3"}"#,
            r#"{"send":"click_a","owner":"page_a","conversation":"conv_a","packet":"changed","request":"req_4"}"#,
        ],
        expect: &[
            r#"{"phase":"uncertain","uncertain_reason":"vendor_ack_missing","receipt_count":1,"vendor_send_count":1,"observer_reconnect_sends":0}"#,
            r#"{"read_request":"req_2","same_receipt":true,"terminal_kind":null}"#,
            r#"{"request":"req_3","same_receipt":true}"#,
            r#"{"request":"req_4","refused":"workbench_click_conflict","retryable":false}"#,
        ],
    },
    Case {
        name: "stop before vendor dispatch",
        steps: &[
            r#"{"send":"click_a","owner":"page_a","hold":"pre_dispatch"}"#,
            r#"{"stop":"click_a","owner":"page_a"}"#,
            r#"{"release":"pre_dispatch"}"#,
            r#"{"stop":"click_a","owner":"page_a"}"#,
        ],
        expect: &[
            r#"{"receipt_count":1,"vendor_send_count":0,"terminal_kind":"cancelled","stop_status":"stopped"}"#,
        ],
    },
    Case {
        name: "ask-before-edit denies only the bound write",
        steps: &[
            r#"{"send":"click_a","owner":"page_a","edit_mode":"ask_before_editing"}"#,
            r#"{"observe":"permission_request","permission":"perm_a","tool":"Write","choices":["allow","deny"],"target_path":"C:/fixture/repo/write.txt","target_root":"C:/fixture/repo","outside_write_root":false}"#,
            r#"{"decide":"perm_a","owner":"page_b","click":"click_a","choice":"allow"}"#,
            r#"{"decide":"perm_a","owner":"page_a","click":"click_a","choice":"not_offered"}"#,
            r#"{"decide":"perm_a","owner":"page_a","click":"click_a","choice":"deny"}"#,
            r#"{"observe":"permission_resolved","permission":"perm_a"}"#,
            r#"{"decide":"perm_a","owner":"page_a","click":"click_a","choice":"allow"}"#,
        ],
        expect: &[
            r#"{"phase":"waiting_for_approval","permission":"perm_a","before":"deny"}"#,
            r#"{"owner":"page_b","refused":"workbench_permission_stale"}"#,
            r#"{"choice":"not_offered","refused":"workbench_permission_choice_refused"}"#,
            r#"{"vendor_replies":["deny"],"file_exists":false,"repeated_reply_refused":"workbench_permission_stale"}"#,
        ],
    },
    Case {
        name: "stop unconfirmed holds capacity and approval is closed",
        steps: &[
            r#"{"send":"click_a","owner":"page_a","fake_children":2,"allow_subagents":true}"#,
            r#"{"observe":"permission_request","permission":"perm_child","child":"child_2"}"#,
            r#"{"stop":"click_a","owner":"page_a"}"#,
            r#"{"decide":"perm_child","owner":"page_a","click":"click_a","choice":"allow"}"#,
            r#"{"observe":"drain_deadline","native_tree_empty":false}"#,
            r#"{"observe":"job_drained","same_native_owner":true}"#,
        ],
        expect: &[
            r#"{"stop_status":"stop_unconfirmed","display":"Stop unconfirmed","capacity_released":false}"#,
            r#"{"stale_permission":"perm_child","vendor_replies":[]}"#,
            r#"{"stop_status":"stopped","descendants_remaining":0,"capacity_released":true}"#,
        ],
    },
    Case {
        name: "owner lease cannot be renewed by a replacement tab",
        steps: &[
            r#"{"pair":"page_a","kind":"browser_page","monotonic_ms":0}"#,
            r#"{"observe":"read_subscriber_disconnected","owner":"page_a"}"#,
            r#"{"renew_owner":"page_a","from":"page_b","monotonic_ms":29999}"#,
            r#"{"observe":"lease_deadline","owner":"page_a","monotonic_ms":30000}"#,
            r#"{"renew_owner":"page_a","from":"page_a","monotonic_ms":30001}"#,
        ],
        expect: &[
            r#"{"at_ms":29999,"owner":"page_a","lease_active":true,"foreign_renewed":false,"refused":"workbench_owner_renew_invalid"}"#,
            r#"{"at_ms":30000,"owner":"page_a","lease_active":false,"cleanup_started":true}"#,
            r#"{"at_ms":30001,"late_renewed":false,"new_admissions":0,"refused":"workbench_owner_expired"}"#,
        ],
    },
    Case {
        name: "stream overflow preserves gap and rejects foreign cursor",
        steps: &[
            r#"{"send":"click_a","owner":"page_a"}"#,
            r#"{"observe":"event_overflow","evicted_through":4}"#,
            r#"{"read":"click_a","owner":"page_a","cursor":{"owner":"page_b","sequence":2}}"#,
            r#"{"read":"click_a","owner":"page_a","cursor":{"owner":"page_a","sequence":2}}"#,
        ],
        expect: &[
            r#"{"cursor_owner":"page_b","refused":"workbench_cursor_scope_mismatch"}"#,
            r#"{"cursor_owner":"page_a","gap":true,"snapshot_present":true,"vendor_send_count":1}"#,
        ],
    },
    Case {
        name: "children default off and foreign roles fail closed",
        steps: &[
            r#"{"send":"click_a","owner":"page_a","default_child_policy":true}"#,
            r#"{"agent":"start","caller":"coordinating_cli","click":"click_a"}"#,
            r#"{"agent":"list","caller":"unrelated_same_user_process","click":"click_a"}"#,
            r#"{"agent":"start","caller":"child_cli","click":"click_a"}"#,
        ],
        expect: &[
            r#"{"allow_subagents":false,"child_limit":0,"native_cli_child_starts":0}"#,
            r#"{"caller":"coordinating_cli","refused":"workbench_subagents_off"}"#,
            r#"{"caller":"unrelated_same_user_process","refused":"workbench_child_authority_refused"}"#,
            r#"{"caller":"child_cli","refused":"workbench_child_authority_refused"}"#,
        ],
    },
    Case {
        name: "four child starts and a higher acknowledged setting",
        steps: &[
            r#"{"send":"click_a","owner":"page_a","allow_subagents":true}"#,
            r#"{"race_child_starts":["child_req_1","child_req_2","child_req_3","child_req_4","child_req_5"]}"#,
            r#"{"observe":"child_terminal","child_request":"child_req_1"}"#,
            r#"{"agent":"start","child_request":"child_req_1","same_binding":true}"#,
            r#"{"agent":"start","child_request":"child_req_6"}"#,
            r#"{"set_child_limit":5,"caution_confirmed":true}"#,
            r#"{"send":"click_b","owner":"page_a","allow_subagents":true}"#,
        ],
        expect: &[
            r#"{"click":"click_a","child_limit":4,"reserved":4,"racing_refusals":1,"native_starts":4}"#,
            r#"{"child_request":"child_req_1","existing_child":true,"new_starts":0}"#,
            r#"{"child_request":"child_req_6","refused":"workbench_child_limit_reached"}"#,
            r#"{"click":"click_b","child_limit":5,"prior_limit_unchanged":true}"#,
        ],
    },
    Case {
        name: "child routing stays with original live turn",
        steps: &[
            r#"{"send":"click_a","owner":"page_a","allow_subagents":true,"scope":"scope_a"}"#,
            r#"{"agent":"start","child_request":"child_req_1","adapter":"adapter_b","packet":"child_packet"}"#,
            r#"{"agent":"send","child":"child_1","message_id":"message_1","text":"continue"}"#,
            r#"{"agent":"read","child":"child_1","from_parent":"click_b"}"#,
            r#"{"agent":"wait","child":"child_1","deadline_ms":1000}"#,
            r#"{"observe":"permission_request","child":"child_1","permission":"perm_child"}"#,
            r#"{"decide":"perm_child","caller":"coordinating_cli","choice":"allow"}"#,
            r#"{"agent":"stop","child":"child_1"}"#,
            r#"{"agent":"list"}"#,
        ],
        expect: &[
            r#"{"child":"child_1","parent_click":"click_a","scope":"scope_a","new_parent_clicks":0}"#,
            r#"{"message_id":"message_1","vendor_send_count":1}"#,
            r#"{"from_parent":"click_b","refused":"workbench_child_authority_refused"}"#,
            r#"{"operation":"wait","new_starts":0}"#,
            r#"{"permission":"perm_child","vendor_replies":[],"human_decision_required":true,"refused":"workbench_permission_stale"}"#,
            r#"{"operation":"list","child_ids":["child_1"]}"#,
        ],
    },
    Case {
        name: "fresh history and exact resume binding",
        steps: &[
            r#"{"send":"click_a","conversation":"conv_a","adapter":"adapter_a","history":"fresh"}"#,
            r#"{"observe":"vendor_session","value":"session-A","adapter":"adapter_a"}"#,
            r#"{"send":"click_b","conversation":"conv_a","adapter":"adapter_b","resume":"session-A"}"#,
            r#"{"send":"click_c","conversation":"conv_a","adapter":"adapter_b","history":"fresh"}"#,
        ],
        expect: &[
            r#"{"click":"click_b","refused":"workbench_history_binding_mismatch","vendor_sends":0}"#,
            r#"{"click":"click_c","conversation":"conv_a","fresh_vendor_session":true,"old_history_loaded":false}"#,
        ],
    },
    Case {
        name: "unverified ask mode is not silently approved",
        steps: &[
            r#"{"configure":"adapter_a","automatic":true,"verified_permission_relay":false}"#,
            r#"{"send":"click_a","edit_mode":"ask_before_editing"}"#,
        ],
        expect: &[
            r#"{"refused":"workbench_edit_mode_unavailable","vendor_sends":0,"alternative":"open_in_terminal"}"#,
        ],
    },
    Case {
        name: "unqualified Grok and Antigravity modes refuse before launch",
        steps: &[
            r#"{"select":"grok","mode":"ask_before_editing","verified_effective_mode":false}"#,
            r#"{"select":"agy","mode":"automatic","verified_child_off":false}"#,
        ],
        expect: &[
            r#"{"adapter":"grok","refused":"workbench_edit_mode_unavailable","vendor_sends":0,"starts":0}"#,
            r#"{"adapter":"agy","refused":"workbench_edit_mode_unavailable","vendor_sends":0,"starts":0}"#,
        ],
    },
    Case {
        name: "ACP sign-in refusal is private and precedes prompt",
        steps: &[
            r#"{"observe":"session_new_error","request_id":2,"error_code":-32000,"message":"Authentication required","private_details":"private-vendor-error-sentinel"}"#,
        ],
        expect: &[
            r#"{"adapter":"grok","hint":"Sign in with grok login in a terminal.","prompt_submissions":0,"authentication_requests":0}"#,
            r#"{"adapter":"agy","hint":"Sign in with agy acp --login in a terminal.","prompt_submissions":0,"authentication_requests":0}"#,
        ],
    },
    Case {
        name: "ACP one-shot permission IDs and native job settlement",
        steps: &[
            r#"{"observe":"request_permission","vendor_request":37,"options":["fixtureAllow","fixtureDeny"]}"#,
            r#"{"decide":"deny","owner":"bound_window"}"#,
            r#"{"observe":"request_permission_replay","vendor_request":37}"#,
            r#"{"stop":"original_job","processes":["cli","child","grandchild"]}"#,
        ],
        expect: &[
            r#"{"vendor_request":37,"relays":1,"allow_replies":0,"replay":"refused"}"#,
            r#"{"stop":"stopped","process_handles_signalled":3}"#,
        ],
    },
    Case {
        name: "private data never enters public projections or logs",
        steps: &[
            r#"{"send":"click_a","owner":"page_a","prompt":"prompt-sentinel-1C","packet":"packet-sentinel-1C"}"#,
            r#"{"observe":"output","text":"stream-sentinel-1C"}"#,
            r#"{"decide":"perm_a","owner":"page_a","choice":"decision-sentinel-1C"}"#,
            r#"{"observe":"vendor_fault_with_raw_frame","contains_private_values":true}"#,
            r#"{"inspect":["public_trail","trail_query","/mcp","unredacted_logs"],"include_errors":true}"#,
        ],
        expect: &[
            r#"{"private_witnesses":["prompt-sentinel-1C","packet-sentinel-1C","stream-sentinel-1C","decision-sentinel-1C"]}"#,
            r#"{"sentinel_count":{"public_trail":0,"trail_query":0,"/mcp":0,"unredacted_logs":0}}"#,
            r#"{"public_projection":{"event_kind":"turn_status","phase":"terminal"}}"#,
        ],
    },
    Case {
        name: "shared browser session cannot claim another page",
        steps: &[
            r#"{"pair":"page_a","kind":"browser_page","page_session":"authenticated_a"}"#,
            r#"{"claim":"page_a","from":"page_b","same_admin_cookie":true,"same_browser_pid":true}"#,
            r#"{"observe":"owner_close","owner":"page_a"}"#,
            r#"{"renew_owner":"page_a","from":"page_a"}"#,
        ],
        expect: &[
            r#"{"from":"page_b","refused":"workbench_owner_unverified","owner_ids_shared":false}"#,
            r#"{"from":"page_a","refused":"workbench_owner_closed","new_admissions":0}"#,
        ],
    },
    Case {
        name: "human Stop drains only the selected child",
        steps: &[
            r#"{"pair":"page_a","click":"click_a","fake_children":2,"allow_subagents":true}"#,
            r#"{"observe":"permission_request","child":"child_1","permission":"perm_a"}"#,
            r#"{"stop":"click_a","owner":"page_a","child_id":"child_1"}"#,
            r#"{"decide":"perm_a","owner":"page_a","click":"click_a","choice":"allow"}"#,
            r#"{"observe":"job_drained","child":"child_1"}"#,
            r#"{"observe":"output","child":"child_2","text":"sibling continues"}"#,
        ],
        expect: &[
            r#"{"child":"child_1","stop_status":"stopped","descendants_remaining":0,"allowance_released":false}"#,
            r#"{"child":"child_2","stop_status":"running","output":"sibling continues"}"#,
            r#"{"click":"click_a","stop_status":"running","phase":"streaming"}"#,
            r#"{"refused":"workbench_permission_stale","vendor_permission_replies":0}"#,
        ],
    },
    Case {
        name: "Propose Options and Help use verified read only policy",
        steps: &[
            r#"{"send":"click_a","feature":"propose_options","turn_kind":"read_only","edit_mode":"read_only","allow_subagents":false}"#,
            r#"{"observe":"write_request","click":"click_a"}"#,
            r#"{"agent":"start","caller":"coordinating_cli","click":"click_a"}"#,
            r#"{"send":"click_b","feature":"help","turn_kind":"read_only","edit_mode":"read_only","adapter_can_enforce":false}"#,
        ],
        expect: &[
            r#"{"click":"click_a","effective_edit_mode":"read_only","file_writes":0,"write_approvals":0}"#,
            r#"{"refused":"workbench_subagents_off","child_starts":0}"#,
            r#"{"click":"click_b","refused":"workbench_edit_mode_unavailable","vendor_sends":0}"#,
        ],
    },
    Case {
        name: "child limit can rise only from confirmed owner settings",
        steps: &[
            r#"{"settings_read":"AgentSettings","section":"","revision":"settings_a","childLimit":5,"childLimitCautionAcceptedFor":null}"#,
            r#"{"send":"click_a","owner":"page_a","allow_subagents":true}"#,
            r#"{"attempt":"settings_elevation","caller":"coordinating_cli","child_limit":5,"caution_confirmed":true}"#,
            r#"{"send":"click_b","owner":"page_a","packet_fields":{"child_limit":5,"caution_confirmed":true}}"#,
            r#"{"settings_read":"AgentSettings","section":"","revision":"settings_b","childLimit":5,"childLimitCautionAcceptedFor":4}"#,
            r#"{"send":"click_c","owner":"page_a","allow_subagents":true}"#,
        ],
        expect: &[
            r#"{"click":"click_a","refused":"workbench_child_limit_caution_required","vendor_sends":0}"#,
            r#"{"caller":"coordinating_cli","refused":"workbench_invalid_request","settings_changed":false}"#,
            r#"{"click":"click_b","refused":"workbench_invalid_request","settings_changed":false,"vendor_sends":0}"#,
            r#"{"click":"click_c","refused":"workbench_child_limit_caution_required","vendor_sends":0}"#,
        ],
    },
    Case {
        name: "child request and message conflicts have no duplicate effects",
        steps: &[
            r#"{"agent":"start","child_request_id":"req_a","packet":"fixed_a","adapter":"adapter_a"}"#,
            r#"{"agent":"start","child_request_id":"req_a","packet":"changed","adapter":"adapter_a"}"#,
            r#"{"agent":"send","child":"child_1","message_id":"msg_a","message":"first"}"#,
            r#"{"agent":"send","child":"child_1","message_id":"msg_a","message":"different"}"#,
        ],
        expect: &[
            r#"{"child_request_id":"req_a","refused":"workbench_child_request_conflict","native_starts":1}"#,
            r#"{"message_id":"msg_a","refused":"workbench_child_message_conflict","vendor_message_sends":1}"#,
        ],
    },
    Case {
        name: "second concurrent send cannot get a receipt or launch",
        steps: &[
            r#"{"send":"click_a","owner":"page_a","conversation":"conv_a","hold":"pre_dispatch"}"#,
            r#"{"send":"click_b","owner":"page_a","conversation":"conv_a","packet":"frozen_b"}"#,
            r#"{"release":"pre_dispatch"}"#,
        ],
        expect: &[
            r#"{"click":"click_b","refused":"workbench_active_turn_conflict","retryable":false}"#,
            r#"{"conversation":"conv_a","receipt_count":1,"vendor_sends":1}"#,
        ],
    },
    Case {
        name: "only the bound human may answer a child",
        steps: &[
            r#"{"observe":"permission_request","child":"child_1","permission":"perm_a","target_path":"C:/fixture/other/edit.txt","target_root":"C:/fixture/repo","outside_write_root":true}"#,
            r#"{"decide":"perm_a","caller":"coordinating_cli","click":"click_a","choice":"allow"}"#,
            r#"{"decide":"perm_missing","owner":"page_b","click":"click_a","choice":"deny"}"#,
            r#"{"decide":"perm_a","owner":"page_b","click":"click_a","choice":"deny"}"#,
            r#"{"decide":"perm_a","owner":"page_a","click":"click_a","choice":"deny"}"#,
        ],
        expect: &[
            r#"{"caller":"coordinating_cli","refused":"workbench_permission_stale"}"#,
            r#"{"owner":"page_b","same_missing_and_present_refusal":true,"refused":"workbench_permission_stale"}"#,
            r#"{"outside_write_root":true,"offered_actions":["deny","cancel"],"vendor_replies":["deny"]}"#,
        ],
    },
    Case {
        name: "child cursor is scoped and an empty read has no continuation",
        steps: &[
            r#"{"agent":"read","child":"child_1","cursor":{"owner":"page_a","conversation":"conv_a","click":"click_a","parent_process_owner":"proc_a","child":"child_2","sequence":1}}"#,
            r#"{"agent":"read","child":"child_1","cursor":{"owner":"page_a","conversation":"conv_a","click":"click_a","parent_process_owner":"proc_a","child":"child_1","sequence":1},"new_events":0}"#,
        ],
        expect: &[
            r#"{"cursor_child":"child_2","refused":"workbench_cursor_scope_mismatch"}"#,
            r#"{"events":[],"next_cursor":null,"gap":false,"snapshot_present":true,"new_starts":0}"#,
        ],
    },
    Case {
        name: "receipt pins digest, paths and exact execution route",
        steps: &[
            r#"{"send":"click_a","owner":"page_a","packet_sha256":"frozen","history":{"kind":"resume","vendor_session_id":"session-A"},"scope":"scope_a"}"#,
            r#"{"observe":"receipt_before_dispatch","packet_sha256":"frozen","executable":"fake-claude","adapter_version":"1.0.0","destination":"fixture-provider","effective_edit_mode":"ask_before_editing","intended_write_folder":"C:/fixture/repo"}"#,
            r#"{"send":"click_a","owner":"page_a","packet_sha256":"altered","scope":"scope_a"}"#,
        ],
        expect: &[
            r#"{"receipt_count":1,"vendor_session_id":"session-A","history_kind":"resume","scope":"scope_a","vendor_sends":1}"#,
            r#"{"changed_digest":"altered","refused":"workbench_click_conflict"}"#,
        ],
    },
];

const FRAMES: &str = r#"[
    {
      "name": "browser hello",
      "request": {"id":"00000000000000000000000000000001","request":{"hello":{"protocol":1,"owner_kind":"browser_page"}}},
      "reply": {"id":"00000000000000000000000000000001","outcome":{"status":"hello","protocol":1,"owner_id":"10000000000000000000000000000001","lease_ms":30000}}
    },
    {
      "name": "one admitted observation",
      "event": {"event":{"kind":"turn","cursor":{"owner_id":"10000000000000000000000000000001","conversation_id":"20000000000000000000000000000001","click_id":"30000000000000000000000000000001","sequence":1},"turn":{"receipt":{"owner_id":"10000000000000000000000000000001","conversation_id":"20000000000000000000000000000001","click_id":"30000000000000000000000000000001","process_owner_id":"40000000000000000000000000000001","adapter_id":"claude","packet_id":"50000000000000000000000000000001","packet_sha256":"9898989898989898989898989898989898989898989898989898989898989898","intended_write_folder":"C:/fixture/repo","read_scope_id":"5151515151515151515151515151515151515151515151515151515151515151","executable":"C:/fixture/bin/fake-agent.exe","adapter_version":"1.0.0","destination":"fixture-provider","effective_edit_mode":"ask_before_editing","history":{"kind":"fresh"},"turn_kind":"work","allow_subagents":false,"child_limit":0},"phase":"admitted","vendor_session_id":null,"vendor_turn_id":null,"terminal_kind":null,"uncertain_reason":null,"stop_status":"not_started"}}}
    },
    {
      "name": "stale approval",
      "request": {"id":"00000000000000000000000000000002","request":{"decide_permission":{"conversation_id":"20000000000000000000000000000001","click_id":"30000000000000000000000000000001","permission_id":"60000000000000000000000000000001","choice_id":"deny"}}},
      "reply": {"id":"00000000000000000000000000000002","outcome":{"status":"refused","code":"workbench_permission_stale","retryable":false}}
    }
  ]"#;

const REFUSALS: &[&str] = &[
    "workbench_invalid_request",
    "workbench_protocol_mismatch",
    "workbench_owner_unverified",
    "workbench_owner_renew_invalid",
    "workbench_owner_expired",
    "workbench_owner_closed",
    "workbench_turn_not_found",
    "workbench_click_conflict",
    "workbench_active_turn_conflict",
    "workbench_admission_capacity",
    "workbench_admission_unavailable",
    "workbench_packet_binding_mismatch",
    airk_core::workbench_admission::SEND_CLAIM_EXPIRED,
    "workbench_history_binding_mismatch",
    "workbench_edit_mode_unavailable",
    "workbench_route_unavailable",
    "workbench_client_not_signed_in",
    "workbench_client_auth_unavailable",
    "workbench_codex_import_timeout",
    "workbench_codex_startup_unavailable",
    "workbench_cursor_scope_mismatch",
    "workbench_permission_stale",
    "workbench_permission_choice_refused",
    "workbench_permission_relay_unavailable",
    "workbench_subagents_off",
    "workbench_child_authority_refused",
    "workbench_child_not_live",
    "workbench_child_limit_reached",
    "workbench_child_request_conflict",
    "workbench_child_message_conflict",
    "workbench_settings_unavailable",
    "workbench_child_limit_caution_required",
];

fn json_object(raw: &str) -> Value {
    let decoded = serde_json::from_str::<Value>(raw).unwrap_or_else(|error| {
        panic!("invalid Workbench fixture JSON ({error}): {raw}");
    });
    assert!(decoded.is_object(), "{raw}");
    decoded
}

fn agent_frames() -> Vec<Value> {
    const CHILD: &str = "70000000000000000000000000000001";
    const CHILD_REQUEST: &str = "71000000000000000000000000000001";
    const MESSAGE: &str = "72000000000000000000000000000001";
    const OWNER: &str = "10000000000000000000000000000001";
    const CONVERSATION: &str = "20000000000000000000000000000001";
    const CLICK: &str = "30000000000000000000000000000001";
    const PARENT_PROCESS_OWNER: &str = "40000000000000000000000000000001";
    let packet = json!({"fixture_packet":"child-packet-a"});
    let cursor = json!({
        "owner_id":OWNER,
        "conversation_id":CONVERSATION,
        "click_id":CLICK,
        "parent_process_owner_id":PARENT_PROCESS_OWNER,
        "child_id":CHILD,
        "sequence":1,
    });
    let cursor_arg = cursor.to_string();
    let child = json!({
        "child_id":CHILD,
        "child_request_id":CHILD_REQUEST,
        "parent_click_id":CLICK,
        "parent_process_owner_id":PARENT_PROCESS_OWNER,
        "process_owner_id":"73000000000000000000000000000001",
        "adapter_id":"claude",
        "phase":"streaming",
        "stop_status":"running",
        "vendor_session_id":"child-vendor-session",
        "vendor_turn_id":"child-vendor-turn",
        "terminal_kind":null,
        "uncertain_reason":null,
    });
    let mut admitted = child.clone();
    admitted["phase"] = json!("admitted");
    admitted["stop_status"] = json!("not_started");
    admitted["vendor_session_id"] = Value::Null;
    admitted["vendor_turn_id"] = Value::Null;
    let mut stopped = child.clone();
    stopped["phase"] = json!("terminal");
    stopped["terminal_kind"] = json!("cancelled");
    stopped["stop_status"] = json!("stopped");
    let steps = [
        (
            "start",
            vec![
                "start",
                "--adapter",
                "claude",
                "--child-request-id",
                CHILD_REQUEST,
                "--packet-stdin",
            ],
            Some(packet.to_string()),
            json!({"start":{"adapter_id":"claude","child_request_id":CHILD_REQUEST,"packet":packet}}),
            json!({"status":"child","child":admitted}),
        ),
        (
            "send",
            vec![
                "send",
                "--child-id",
                CHILD,
                "--message-id",
                MESSAGE,
                "--message-stdin",
            ],
            Some("continue".into()),
            json!({"send":{"child_id":CHILD,"message_id":MESSAGE,"message":"continue"}}),
            json!({"status":"child","child":child}),
        ),
        (
            "read",
            vec!["read", "--child-id", CHILD, "--cursor", &cursor_arg],
            None,
            json!({"read":{"child_id":CHILD,"cursor":cursor}}),
            json!({"status":"child_read","child":child,"events":[],"next_cursor":null,"gap":false}),
        ),
        (
            "wait",
            vec!["wait", "--child-id", CHILD, "--deadline-ms", "1000"],
            None,
            json!({"wait":{"child_id":CHILD,"deadline_ms":1000}}),
            json!({
                "status":"child_read","child":child,
                "events":[{"kind":"output","cursor":cursor,"text":"child canary"}],
                "next_cursor":cursor,"gap":false,
            }),
        ),
        (
            "stop",
            vec!["stop", "--child-id", CHILD],
            None,
            json!({"stop":{"child_id":CHILD}}),
            json!({"status":"child","child":stopped}),
        ),
        (
            "list",
            vec!["list"],
            None,
            json!({"list":{}}),
            json!({"status":"children","children":[stopped]}),
        ),
    ];
    steps
        .into_iter()
        .enumerate()
        .map(|(index, (method, tail, stdin, request, outcome))| {
            let id = format!("{:032x}", index + 0x80);
            let mut argv = vec!["airk", "workbench", "agent"];
            argv.extend(tail);
            json!({
                "method":method,
                "argv":argv,
                "stdin":stdin,
                "request":{"protocol":1,"id":id,"request":request},
                "reply":{"protocol":1,"id":id,"outcome":outcome},
            })
        })
        .collect()
}

#[test]
fn workbench_lifecycle_semantic_cases() {
    let mut names = BTreeSet::new();
    let refusals: BTreeSet<_> = REFUSALS.iter().copied().collect();
    assert_eq!(refusals.len(), REFUSALS.len());
    let cases: Vec<_> = CASES
        .iter()
        .map(|case| {
            assert!(names.insert(case.name), "duplicate case {}", case.name);
            let steps: Vec<_> = case.steps.iter().map(|row| json_object(row)).collect();
            let expect: Vec<_> = case.expect.iter().map(|row| json_object(row)).collect();
            assert!(!steps.is_empty() && !expect.is_empty());
            for row in &expect {
                if let Some(code) = row.get("refused").and_then(Value::as_str) {
                    assert!(refusals.contains(code), "{}: {code}", case.name);
                    assert!(
                        row.get("retryable")
                            .is_none_or(|retryable| retryable == false)
                    );
                }
            }
            json!({"name":case.name,"steps":steps,"expect":expect})
        })
        .collect();
    let frames: Vec<Value> = serde_json::from_str(FRAMES).expect("valid owner wire examples");
    for frame in &frames {
        if let Some(reply) = frame.get("reply") {
            assert_eq!(frame["request"]["id"], reply["id"]);
            if let Some(code) = reply["outcome"]["code"].as_str() {
                assert!(refusals.contains(code));
                assert_eq!(reply["outcome"]["retryable"], false);
            }
        }
    }
    let mut agent = agent_frames();
    let actual_methods: Vec<_> = agent
        .iter()
        .map(|frame| frame["method"].as_str().unwrap())
        .collect();
    assert_eq!(
        actual_methods,
        ["start", "send", "read", "wait", "stop", "list"]
    );
    let refused = json!({
        "protocol":1,
        "id":"00000000000000000000000000000086",
        "outcome":{"status":"refused","code":"workbench_child_authority_refused","retryable":false},
    });
    agent.push(json!({
        "method":"list",
        "argv":["airk","workbench","agent","list"],
        "stdin":null,
        "request":{"protocol":1,"id":"00000000000000000000000000000086","request":{"list":{}}},
        "reply":refused,
        "stdout":format!("{refused}\n"),
        "stderr":"",
        "exit_code":1,
    }));
    for frame in &agent {
        let method = frame["method"].as_str().unwrap();
        assert_eq!(frame["argv"][3], method);
        assert!(frame["request"]["request"][method].is_object());
        assert_eq!(frame["request"]["id"], frame["reply"]["id"]);
        assert_eq!(frame["request"]["protocol"], 1);
        assert_eq!(frame["reply"]["protocol"], 1);
    }
    let roster: Vec<_> = REFUSALS
        .iter()
        .map(|code| json!({"code":code,"retryable":false}))
        .collect();
    let document = json!({
        "schema":"airk.i2.workbench-lifecycle-cases/1",
        "frames":frames,
        "agent_frames":agent,
        "refusals":roster,
        "cases":cases,
    });
    let rendered = serde_json::to_string_pretty(&document).unwrap() + "\n";
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/split/i2/workbench_lifecycle/cases.json");
    if std::env::var_os("AIRK_WRITE_WORKBENCH_LIFECYCLE_CASES").as_deref() == Some(OsStr::new("1"))
    {
        std::fs::write(&path, &rendered).unwrap();
    }
    let saved = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    assert_eq!(serde_json::from_str::<Value>(&saved).unwrap(), document);
    assert_eq!(saved, rendered);
}

#[test]
fn workbench_native_admission_claim_vectors() {
    use airk_core::{
        combined_reads::{QualifiedOrigin, SelectedScopeObservation},
        identity::Incarnation,
        workbench_packet::TurnRequest,
    };

    let schema = airkctl::contract::schema_document();
    let binding = &schema["$defs"]["WorkbenchAdmissionBinding"];
    assert!(
        binding["required"]
            .as_array()
            .unwrap()
            .contains(&json!("intended_write_folder"))
    );
    assert_eq!(
        binding["properties"]["intended_write_folder"]["type"],
        json!(["string", "null"])
    );

    let packet_vectors: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../airk-core/tests/fixtures/workbench_packet/cases-v1.json"
    )))
    .unwrap();
    let vector = &packet_vectors["cases"][0];
    assert_eq!(vector["name"], "unicode_and_line_boundaries");
    let origin: QualifiedOrigin = serde_json::from_value(packet_vectors["origin"].clone()).unwrap();
    let transfer = |plane, operation, owner, instance: &str, scope_byte: &str| {
        let id = |prefix| format!("{prefix}00000000000000000000000000000{instance}");
        let scope = json!({
            "project_ids":origin.project_ids,"index_ids":[origin.index_id],
            "selection":{"owner":owner,"scope_identity":scope_byte.repeat(32),"catalog_revision":1},
            "member_availability":"report","identity":(if plane == "I2" { "37" } else { "38" }).repeat(32),
        });
        let claim = json!({
            "schema":"airk.workbench.admission-claim/1",
            "claim_id":id(7),"conversation_id":id(2),"click_id":id(3),"owner_generation":id(1),
            "packet":{
                "schema":"airk.workbench.turn-request/1",
                "packet_id":id(5),"read_scope_id":scope["selection"]["scope_identity"],
                "destination":"fixture-provider","prompt":"Canary","history":[],"skill":null,
                "context_enabled":true,"attachment_budget_bytes":4096,
                "attachment_utf8":vector["expected"]["attachment"],"packet_sha256":vector["expected"]["sha256"],
            },
            "captured_scope":scope,"current_scope":scope,"qualified_origins":[origin],
            "binding":{
                "adapter_id":"claude","adapter_version":"fixture/1","executable":"C:/fixture/claude.exe",
                "destination":"fixture-provider","working_directory":"C:/fixture/repo",
                "intended_write_folder":"C:/fixture/repo","history":{"kind":"fresh"},
                "turn_kind":"work","effective_edit_mode":"ask_before_editing",
            },
        });
        for field in [
            "claim_id",
            "conversation_id",
            "click_id",
            "owner_generation",
        ] {
            let _: Incarnation = serde_json::from_value(claim[field].clone()).unwrap();
        }
        let captured: SelectedScopeObservation =
            serde_json::from_value(claim["captured_scope"].clone()).unwrap();
        let current: SelectedScopeObservation =
            serde_json::from_value(claim["current_scope"].clone()).unwrap();
        let packet: TurnRequest = serde_json::from_value(claim["packet"].clone()).unwrap();
        assert_eq!(captured, current);
        assert_eq!(packet.read_scope_id(), current.selection.scope_identity);
        assert_eq!(
            Some(packet.destination()),
            claim["binding"]["destination"].as_str()
        );
        packet
            .validate_with_origins(|candidate| candidate == &origin)
            .unwrap();
        let native_request = (plane == "I2").then(|| {
            let frame = json!({"workbench_admission_claim":{"transfer":{
                "claim":claim,"expires_at_ms":5001,
            }}});
            let typed: airkctl::contract::workbench_admission::WorkbenchAdmissionRequest =
                serde_json::from_value(frame.clone()).unwrap();
            assert_eq!(serde_json::to_value(typed).unwrap(), frame);
            frame
        });
        json!({
            "plane":plane,"operation":operation,"claim":claim,"native_request":native_request,
            "expect":{
                "transfers":1,"ui_claim_fields":0,
                "receipt_fields":{
                    "owner_id":claim["owner_generation"],"conversation_id":claim["conversation_id"],
                    "click_id":claim["click_id"],"packet_id":claim["packet"]["packet_id"],
                    "read_scope_id":claim["packet"]["read_scope_id"],"packet_sha256":claim["packet"]["packet_sha256"],
                },
            },
        })
    };
    let document = json!({
        "schema":"airk.workbench.admission-claim-vectors/1",
        "status":"adopted",
        "transfers":[
            transfer("I2", "workbench_admission_claim", "window", "01", "51"),
            transfer("I3", "workbench.admission.claim", "admin", "02", "52"),
        ],
        "cases":[
            {"name":"racing claims from bound host","steps":["claim","claim"],
                "expect":{"transfers":1,"refused":"workbench_packet_binding_mismatch","retryable":false}},
            {"name":"scope replaced after preview","steps":["capture","reselect","claim"],
                "expect":{"transfers":0,"refused":"workbench_packet_binding_mismatch","retryable":false}},
            {"name":"wrong browser generation","steps":["confirm in page A","claim from page B"],
                "expect":{"transfers":0,"refused":"workbench_owner_unverified","retryable":false}},
            {"name":"crash after claim consumption before receipt",
                "steps":["consume","host exits before receipt","replacement offers public click ID"],
                "expect":{"transfers_total":1,"replacement_transfers":0,"replacement_receipts":0,
                    "prior_outcome":"unknown","refused":"workbench_owner_unverified","retryable":false}},
        ],
    });
    let rendered = serde_json::to_string_pretty(&document).unwrap() + "\n";
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/split/i2/workbench_lifecycle/native-admission-claim.json");
    if std::env::var_os("AIRK_WRITE_WORKBENCH_LIFECYCLE_CASES").as_deref() == Some(OsStr::new("1"))
    {
        std::fs::write(&path, &rendered).unwrap();
    }
    let saved = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    assert_eq!(saved, rendered);
}

#[cfg(windows)]
struct FixtureChild(std::process::Child);

#[cfg(windows)]
impl Drop for FixtureChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(windows)]
fn launch_workbench(input: std::process::Stdio, output: std::process::Stdio) -> FixtureChild {
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };

    FixtureChild(
        Command::new(env!("CARGO_BIN_EXE_airk"))
            .args(["workbench", "owner-stdio"])
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .stdin(input)
            .stdout(output)
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    )
}

#[cfg(windows)]
#[test]
fn workbench_open_native_stdio_rejects_non_pipe() {
    use std::process::Stdio;

    for (input, output) in [
        (Stdio::piped(), Stdio::null()),
        (Stdio::null(), Stdio::piped()),
    ] {
        let mut host = launch_workbench(input, output);
        drop(host.0.stdin.take());
        assert_eq!(host.0.wait().unwrap().code(), Some(1));
    }
}

#[cfg(windows)]
#[test]
fn workbench_foreign_stdout_pipe_fixture() {
    use std::{
        io::{Read, Write},
        os::windows::io::AsHandle,
    };
    use windows_sys::Win32::Storage::FileSystem::{FILE_GENERIC_WRITE, FILE_READ_ATTRIBUTES};

    if std::env::var_os("AIRK_TEST_WORKBENCH_FOREIGN_PIPE").is_none() {
        return;
    }
    let (_read, write) = std::io::pipe().unwrap();
    let transferred = airk_process::client_owner::duplicate_to_launcher(
        write.as_handle(),
        FILE_GENERIC_WRITE | FILE_READ_ATTRIBUTES,
    )
    .unwrap();
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "pipe-handle={transferred}").unwrap();
    stdout.flush().unwrap();
    std::io::stdin().read_to_end(&mut Vec::new()).unwrap();
}

#[cfg(windows)]
#[test]
fn workbench_open_native_stdio_rejects_distinct_pipe_servers() {
    use std::{
        io::{BufRead, BufReader},
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::{Command, Stdio},
        sync::mpsc,
        time::Duration,
    };
    use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;

    let mut foreign = FixtureChild(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "workbench_foreign_stdout_pipe_fixture",
                "--nocapture",
            ])
            .env("AIRK_TEST_WORKBENCH_FOREIGN_PIPE", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let log = BufReader::new(foreign.0.stdout.take().unwrap());
    let (ready, handle) = mpsc::sync_channel(1);
    let reader = std::thread::spawn(move || {
        for line in log.lines().map_while(Result::ok) {
            if let Some(raw) = line.strip_prefix("pipe-handle=") {
                let transferred = raw.parse::<usize>().unwrap();
                // SAFETY: the controlled child duplicated this fresh handle
                // into this parent and transferred ownership through the pipe.
                let owned = unsafe { OwnedHandle::from_raw_handle(transferred as _) };
                if ready.send(owned).is_err() {
                    break;
                }
            }
        }
    });
    let writer = handle.recv_timeout(Duration::from_secs(5)).unwrap();
    let mut peer = 0;
    // SAFETY: the transferred handle is retained and peer is writable.
    assert_ne!(
        unsafe { GetNamedPipeServerProcessId(writer.as_raw_handle(), &mut peer) },
        0
    );
    assert_eq!(peer, foreign.0.id());

    let mut host = launch_workbench(Stdio::piped(), Stdio::from(writer));
    drop(host.0.stdin.take());
    assert_eq!(host.0.wait().unwrap().code(), Some(1));

    drop(foreign.0.stdin.take());
    assert!(foreign.0.wait().unwrap().success());
    reader.join().unwrap();
}

#[cfg(windows)]
struct AdmissionClient {
    process: FixtureChild,
    input: std::process::ChildStdin,
    replies: std::sync::mpsc::Receiver<Value>,
    owner: airk_core::identity::Incarnation,
}

#[cfg(windows)]
impl AdmissionClient {
    fn open() -> Self {
        use std::process::Stdio;
        Self::bind(launch_workbench(Stdio::piped(), Stdio::piped()))
    }

    fn bind(process: FixtureChild) -> Self {
        Self::negotiate(process, "vscode_panel")
    }

    fn negotiate(process: FixtureChild, kind: &str) -> Self {
        let mut client = Self::from_process(process);
        let hello = client.exchange(json!({"hello":{"protocol":1,"owner_kind":kind}}));
        assert_eq!(hello["status"], "hello");
        client.owner = serde_json::from_value(hello["owner_id"].clone()).unwrap();
        client
    }

    fn from_process(mut process: FixtureChild) -> Self {
        use std::sync::mpsc;
        let input = process.0.stdin.take().unwrap();
        let mut output = process.0.stdout.take().unwrap();
        let (replies, receiver) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            while let Ok(Some(frame)) = airk_ipc::frame::read_frame::<_, Value>(&mut output) {
                if replies.send(frame).is_err() {
                    break;
                }
            }
        });
        Self {
            process,
            input,
            replies: receiver,
            owner: airk_core::identity::Incarnation::from_bytes([0; 16]),
        }
    }

    fn exchange(&mut self, body: Value) -> Value {
        let id = "00000000000000000000000000000001";
        airk_ipc::frame::write_frame(&mut self.input, &json!({"id":id,"request":body})).unwrap();
        let frame = self
            .replies
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        assert_eq!(frame["id"], id);
        let _: airkctl::contract::workbench_owner::WorkbenchOwnerOutputFrame =
            serde_json::from_value(frame.clone()).expect("generated owner frame matches runtime");
        frame["outcome"].clone()
    }

    fn close(mut self) {
        assert_eq!(
            self.exchange(json!({"close_owner":{}}))["status"],
            "owner_closed"
        );
        drop(self.input);
        assert!(self.process.0.wait().unwrap().success());
    }
}

fn fixture_claim(owner: airk_core::identity::Incarnation) -> Value {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../fixtures/split/i2/workbench_lifecycle/native-admission-claim.json"
    ))
    .unwrap();
    let mut claim = vectors["transfers"][0]["claim"].clone();
    claim["owner_generation"] = json!(owner);
    claim
}

#[cfg(windows)]
#[test]
fn terminal_owner_requires_shared_windows_console_and_keeps_native_claim_guards() {
    use std::{
        os::windows::{
            ffi::OsStrExt,
            io::{AsRawHandle, FromRawHandle, OwnedHandle},
        },
        ptr::{null, null_mut},
    };
    use windows_sys::Win32::{
        Foundation::WAIT_OBJECT_0,
        System::Threading::{
            CREATE_NEW_CONSOLE, CreateProcessW, GetExitCodeProcess, PROCESS_INFORMATION,
            STARTF_USESHOWWINDOW, STARTUPINFOW, TerminateProcess, WaitForSingleObject,
        },
    };

    const SW_HIDE: u16 = 0;
    let image = std::env::current_exe().unwrap();
    let executable: Vec<u16> = image.as_os_str().encode_wide().chain([0]).collect();
    let arguments = format!(
        "\"{}\" --exact workbench_hidden_console_fixture --ignored --nocapture",
        image.to_str().unwrap()
    );
    let mut command: Vec<u16> = arguments.encode_utf16().chain([0]).collect();
    let startup = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        dwFlags: STARTF_USESHOWWINDOW,
        wShowWindow: SW_HIDE,
        ..Default::default()
    };
    let mut process = PROCESS_INFORMATION::default();
    // SAFETY: all buffers live through the call and are correctly sized.
    // This test process gets a hidden console and inherits no handles.
    let created = unsafe {
        CreateProcessW(
            executable.as_ptr(),
            command.as_mut_ptr(),
            null(),
            null(),
            0,
            CREATE_NEW_CONSOLE,
            null_mut(),
            null(),
            &startup,
            &mut process,
        )
    };
    assert_ne!(
        created,
        0,
        "create native console fixture: {}",
        std::io::Error::last_os_error()
    );
    // SAFETY: successful process creation transfers both handles to the caller.
    let (process, _thread) = unsafe {
        (
            OwnedHandle::from_raw_handle(process.hProcess),
            OwnedHandle::from_raw_handle(process.hThread),
        )
    };
    // SAFETY: the handle stays valid until after the wait and status read.
    let observed = unsafe { WaitForSingleObject(process.as_raw_handle(), 20_000) };
    if observed != WAIT_OBJECT_0 {
        // SAFETY: terminate only the just-created fixture through its retained handle.
        unsafe {
            TerminateProcess(process.as_raw_handle(), 1);
            WaitForSingleObject(process.as_raw_handle(), 5_000);
        }
        panic!("native console fixture did not finish: {observed}");
    }
    let mut code = u32::MAX;
    // SAFETY: the handle is live and code points to writable storage.
    assert_ne!(
        unsafe { GetExitCodeProcess(process.as_raw_handle(), &mut code) },
        0
    );
    assert_eq!(code, 0, "native console fixture failed");
}

#[cfg(windows)]
#[test]
#[ignore = "launched by the native Windows console fixture"]
fn workbench_hidden_console_fixture() {
    use airkctl::contract::workbench_admission::native_claim_clock_ms;
    use std::{
        io::IsTerminal,
        process::{Command, Stdio},
    };
    use windows_sys::Win32::System::Console::FreeConsole;

    assert!(
        std::io::stdin().is_terminal(),
        "fixture must have live console input"
    );

    let detached = launch_workbench(Stdio::piped(), Stdio::piped());
    let mut detached = AdmissionClient::from_process(detached);
    assert_eq!(
        detached.exchange(json!({"hello":{"protocol":1,"owner_kind":"terminal_console"}}))["code"],
        "workbench_owner_unverified"
    );
    assert_eq!(
        detached.exchange(json!({"hello":{"protocol":1,"owner_kind":"vscode_panel"}}))["status"],
        "hello"
    );
    detached.close();

    let process = FixtureChild(
        Command::new(env!("CARGO_BIN_EXE_airk"))
            .args(["workbench", "owner-stdio"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let mut host = AdmissionClient::negotiate(process, "terminal_console");
    assert_eq!(
        host.exchange(json!({"hello":{"protocol":1,"owner_kind":"vscode_panel"}}))["code"],
        "workbench_protocol_mismatch"
    );
    assert_eq!(
        host.exchange(json!({"renew_owner":{}}))["status"],
        "owner_renewed"
    );

    let claim = fixture_claim(host.owner);
    let mut foreign = claim.clone();
    foreign["owner_generation"] = json!("eb000000000000000000000000000001");
    assert_eq!(
        host.exchange(transfer_claim(foreign, native_claim_clock_ms() + 5_000))["code"],
        "workbench_owner_unverified"
    );
    let mut admin = claim.clone();
    admin["captured_scope"]["selection"]["owner"] = json!("admin");
    admin["current_scope"] = admin["captured_scope"].clone();
    assert_eq!(
        host.exchange(transfer_claim(admin, native_claim_clock_ms() + 5_000))["code"],
        "workbench_packet_binding_mismatch"
    );
    assert_eq!(
        host.exchange(transfer_claim(claim.clone(), native_claim_clock_ms()))["code"],
        "workbench_packet_binding_mismatch"
    );
    let original = transfer_claim(claim.clone(), native_claim_clock_ms() + 5_000);
    assert_eq!(
        host.exchange(original.clone())["status"],
        "workbench_admission_held"
    );
    assert_eq!(
        host.exchange(original)["code"],
        "workbench_packet_binding_mismatch"
    );
    let mut substituted = send_claim(&claim);
    substituted["send"]["packet"]["prompt"] = json!("refuse before vendor spawn");
    assert_eq!(
        host.exchange(substituted)["code"],
        "workbench_packet_binding_mismatch"
    );
    assert_eq!(
        host.exchange(send_claim(&claim))["code"],
        "workbench_packet_binding_mismatch"
    );

    // SAFETY: only detach this disposable launcher from its hidden console.
    // Its pipe handles stay live while the child proves session revocation.
    assert_ne!(unsafe { FreeConsole() }, 0);
    assert!(host.process.0.wait().unwrap().success());
}

#[cfg(all(windows, debug_assertions, feature = "test-support"))]
#[test]
fn standalone_owner_prepares_and_holds_without_starting_an_agent() {
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };

    let scratch = tempfile::Builder::new()
        .prefix("airk-workbench-known-folders-")
        .tempdir()
        .unwrap();
    let root = scratch.path();
    for folder in ["profile", "local", "roaming"] {
        std::fs::create_dir(root.join(folder)).unwrap();
    }
    let process = FixtureChild(
        Command::new(env!("CARGO_BIN_EXE_airk"))
            .args(["workbench", "owner-stdio"])
            .env_clear()
            .envs(std::env::vars_os().filter(|(key, _)| {
                matches!(
                    key.to_ascii_uppercase().to_str(),
                    Some("SYSTEMROOT" | "WINDIR")
                )
            }))
            .env("TEMP", std::env::temp_dir())
            .env("TMP", std::env::temp_dir())
            .env("AIRK_TEST_WORKBENCH_KNOWN_FOLDERS", root)
            .env("APPDATA", root.join("roaming"))
            .env("LOCALAPPDATA", root.join("local"))
            .env("USERPROFILE", root.join("profile"))
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let mut host = AdmissionClient::bind(process);
    let before = host.exchange(json!({"capabilities":{}}));
    let clients = before["clients"].as_array().unwrap();
    assert_eq!(clients.len(), 5);
    assert!(clients.iter().all(|client| client["executable"].is_null()));

    let fixtures = [
        (
            "claude",
            "roaming/npm/node_modules/@anthropic-ai/claude-code/bin/claude.exe",
        ),
        (
            "copilot",
            "roaming/npm/node_modules/@github/copilot/node_modules/@github/copilot-win32-x64/copilot.exe",
        ),
        ("grok", "profile/.grok/bin/grok.exe"),
        ("agy", "local/agy/bin/agy.exe"),
        ("codex", "local/Programs/OpenAI/Codex/bin/codex.exe"),
    ];
    for (_, relative) in fixtures {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"provider executable path fixture").unwrap();
    }
    let capabilities = host.exchange(json!({"capabilities":{}}));
    let clients = capabilities["clients"].as_array().unwrap();
    assert_eq!(clients.len(), fixtures.len());
    for (adapter, relative) in fixtures {
        let client = clients
            .iter()
            .find(|client| client["adapter_id"] == adapter)
            .unwrap();
        let executable = Path::new(client["executable"].as_str().unwrap());
        assert_eq!(
            executable,
            root.join(relative).canonicalize().unwrap(),
            "{adapter}"
        );
    }
    let claude = &clients[0];
    assert_eq!(claude["adapter_id"], "claude");
    assert_eq!(claude["available"], true);
    assert_eq!(
        claude["status_label"],
        "Sign-in and billing route unverified Owner permission settings unavailable. Refresh before editing."
    );
    assert_eq!(claude["billing"], "unknown");
    assert_eq!(claude["edit_modes"], json!(["read_only"]));
    let selected = fixture_claim(host.owner);
    let scope = &selected["captured_scope"];
    let preview_binding = json!({"scope":scope,"publication_vector":{
        "authority":scope["identity"],"observed_from_unix_ms":100,"observed_to_unix_ms":110,
        "members":[{"index_id":scope["index_ids"][0],"publication":null}]
    }});
    let reply = host.exchange(json!({"prepare_turn":{
        "conversation_id":selected["conversation_id"],"viewed_revision":selected["click_id"],
        "preview_binding":preview_binding,
        "draft":{
            "revision":selected["click_id"],"read_scope_id":scope["selection"]["scope_identity"],
            "destination":claude["destination"],"prompt":"synthetic preview","history":[],
            "skill":null,"context_enabled":false,"attachment_budget_bytes":null,"evidence":[],
        },
        "captured_scope":scope,"adapter_id":"claude","working_directory":scratch.path(),
        "history":{"kind":"fresh"},"turn_kind":"read_only","edit_mode":"read_only",
    }}));
    assert_eq!(reply["status"], "turn_prepared");
    assert_eq!(reply["binding"]["executable"], claude["executable"]);
    assert!(reply["binding"]["intended_write_folder"].is_null());
    assert_eq!(reply["result"]["outcome"]["request"]["attachment_utf8"], "");
    assert_eq!(reply["result"]["outcome"]["receipt"]["attachment_bytes"], 0);
    let mut claim = json!({"workbench_admission_claim":{"prepared":{
        "conversation_id":selected["conversation_id"],"click_id":selected["click_id"],
        "packet_id":reply["result"]["outcome"]["request"]["packet_id"],"current_scope":scope,
        "preview_binding":preview_binding,"current_binding":preview_binding,
    }}});
    let warning = host.exchange(claim.clone());
    assert_eq!(warning["status"], "snapshot_warning");
    assert_eq!(
        warning["sources"],
        json!([{"index_id":scope["index_ids"][0],"status":"could_not_verify"}])
    );
    claim["workbench_admission_claim"]["prepared"]["send_anyway"] = json!(true);
    assert_eq!(host.exchange(claim)["status"], "workbench_admission_held");
    assert_eq!(
        host.exchange(json!({"read":{
            "conversation_id":selected["conversation_id"],"click_id":selected["click_id"],
        }}))["code"],
        "workbench_turn_not_found"
    );
    host.close();
}

#[cfg(windows)]
fn transfer_claim(claim: Value, expires_at_ms: u64) -> Value {
    json!({"workbench_admission_claim":{"transfer":{"claim":claim,"expires_at_ms":expires_at_ms}}})
}

#[cfg(windows)]
fn send_claim(claim: &Value) -> Value {
    json!({"send":{
        "conversation_id":claim["conversation_id"],"click_id":claim["click_id"],"packet":claim["packet"],
        "adapter_id":claim["binding"]["adapter_id"],"history":claim["binding"]["history"],
        "turn_kind":claim["binding"]["turn_kind"],"edit_mode":claim["binding"]["effective_edit_mode"],
        "allow_subagents":false,
    }})
}

#[test]
fn native_i2_issuer_refuses_foreign_scope_and_duplicate_claim_ids_before_reserving() {
    use airk_core::{identity::Incarnation, scoped_reads::SelectionOwnerKind};
    use airkctl::contract::workbench_admission::{
        WorkbenchAdmissionClaim, WorkbenchAdmissionIssuer,
    };

    let owner = Incarnation::from_bytes([8; 16]);
    let mut issuer = WorkbenchAdmissionIssuer::new(owner);
    let claim: WorkbenchAdmissionClaim = serde_json::from_value(fixture_claim(owner)).unwrap();
    let scope = &claim.captured_scope;
    for kind in [SelectionOwnerKind::Admin, SelectionOwnerKind::Agent] {
        let mut wrong_owner = claim.clone();
        wrong_owner.current_scope.selection.owner = kind;
        assert_eq!(
            issuer.transfer(wrong_owner.clone(), scope, 1, 5_001).err(),
            Some("workbench_packet_binding_mismatch")
        );
        wrong_owner.captured_scope = wrong_owner.current_scope.clone();
        assert_eq!(
            issuer
                .transfer(wrong_owner.clone(), &wrong_owner.captured_scope, 1, 5_001)
                .err(),
            Some("workbench_packet_binding_mismatch")
        );
    }
    issuer.transfer(claim.clone(), scope, 1, 5_001).unwrap();

    let replacement = Incarnation::from_bytes([9; 16]);
    issuer.replace_host(replacement);
    let mut next = claim.clone();
    next.owner_generation = replacement;
    next.click_id = Incarnation::from_bytes([10; 16]);
    assert_eq!(
        issuer.transfer(next.clone(), scope, 2, 5_002).err(),
        Some("workbench_packet_binding_mismatch")
    );
    next.claim_id = Incarnation::from_bytes([11; 16]);
    issuer.transfer(next, scope, 2, 5_002).unwrap();
}

#[cfg(windows)]
#[test]
fn standalone_i2_claim_requires_nullable_folder_and_rejects_lease_fields_and_admin_scope() {
    use airkctl::contract::workbench_admission::native_claim_clock_ms;
    let mut host = AdmissionClient::open();
    let mut claim = fixture_claim(host.owner);
    claim["binding"]["turn_kind"] = json!("read_only");
    claim["binding"]["effective_edit_mode"] = json!("read_only");
    claim["binding"]["intended_write_folder"] = Value::Null;

    let mut missing_folder = claim.clone();
    missing_folder["binding"]
        .as_object_mut()
        .unwrap()
        .remove("intended_write_folder");
    let mut w1_lease = claim.clone();
    w1_lease["w1_lease"] = json!("private-w1-lease");
    let mut w4_lease = claim.clone();
    w4_lease["w4_lease"] = json!("private-w4-lease");
    let mut nested_lease = claim.clone();
    nested_lease["captured_scope"]["selection"]["w4_lease"] = json!("private-w4-lease");
    for (label, invalid) in [
        ("missing write folder", missing_folder),
        ("W1 lease", w1_lease),
        ("W4 lease", w4_lease),
        ("nested W4 lease", nested_lease),
    ] {
        assert_eq!(
            host.exchange(transfer_claim(invalid, native_claim_clock_ms() + 5_000)),
            json!({"status":"refused","code":"workbench_invalid_request","retryable":false}),
            "{label}"
        );
    }

    let mut admin = claim.clone();
    admin["captured_scope"]["selection"]["owner"] = json!("admin");
    admin["current_scope"] = admin["captured_scope"].clone();
    assert_eq!(
        host.exchange(transfer_claim(admin, native_claim_clock_ms() + 5_000)),
        json!({"status":"refused","code":"workbench_packet_binding_mismatch","retryable":false})
    );
    assert_eq!(
        host.exchange(transfer_claim(claim, native_claim_clock_ms() + 5_000)),
        json!({"status":"workbench_admission_held"})
    );
    host.close();
}

#[cfg(windows)]
#[test]
fn standalone_claim_burns_on_substitution_and_cannot_cross_owner_replacement() {
    use airkctl::contract::workbench_admission::{
        WorkbenchAdmissionClaim, WorkbenchAdmissionIssuer, native_claim_clock_ms,
    };
    let mut host = AdmissionClient::open();
    let original = fixture_claim(host.owner);
    let typed: WorkbenchAdmissionClaim = serde_json::from_value(original.clone()).unwrap();
    let mut issuer = WorkbenchAdmissionIssuer::new(host.owner);
    let now = native_claim_clock_ms();
    let request = issuer
        .transfer(typed.clone(), &typed.captured_scope, now, now + 5_000)
        .unwrap();
    let transfer = serde_json::to_value(&request).unwrap();
    assert_eq!(
        host.exchange(transfer.clone()),
        json!({"status":"workbench_admission_held"})
    );
    assert_eq!(
        host.exchange(transfer.clone())["code"],
        "workbench_packet_binding_mismatch"
    );
    let mut substituted = send_claim(&original);
    substituted["send"]["packet"]["prompt"] =
        json!("another prompt with unchanged attachment digest");
    assert_eq!(
        host.exchange(substituted)["code"],
        "workbench_packet_binding_mismatch"
    );
    assert_eq!(
        host.exchange(send_claim(&original))["code"],
        "workbench_packet_binding_mismatch"
    );

    host.process.0.kill().unwrap();
    host.process.0.wait().unwrap();
    let mut replacement = AdmissionClient::open();
    assert_ne!(replacement.owner, typed.owner_generation);
    assert_eq!(
        replacement.exchange(transfer)["code"],
        "workbench_owner_unverified"
    );
    assert_eq!(
        replacement.exchange(send_claim(&original))["code"],
        "workbench_packet_binding_mismatch"
    );
    issuer.replace_host(replacement.owner);
    let mut replay = typed.clone();
    replay.owner_generation = replacement.owner;
    let now = native_claim_clock_ms();
    assert_eq!(
        issuer
            .transfer(replay, &typed.captured_scope, now, now + 5_000)
            .err(),
        Some("workbench_packet_binding_mismatch")
    );
    replacement.close();
}

#[cfg(windows)]
#[test]
fn standalone_claim_expires_and_scope_change_revokes_without_disclosure() {
    use airkctl::contract::{SessionRequest, workbench_admission::native_claim_clock_ms};
    let mut host = AdmissionClient::open();
    let mut claim = fixture_claim(host.owner);
    claim["packet"]["prompt"] = json!("private_workbench_claim_sentinel");
    let expired = transfer_claim(claim.clone(), native_claim_clock_ms());
    let public_request = json!({"id":"00000000000000000000000000000001","request":expired});
    assert!(serde_json::from_value::<SessionRequest>(public_request).is_err());
    assert!(serde_json::from_value::<airk_core::service::ControlMethod>(expired.clone()).is_err());
    let refusal = host.exchange(expired);
    assert_eq!(
        refusal,
        json!({"status":"refused","code":"workbench_packet_binding_mismatch","retryable":false})
    );
    let transfer = transfer_claim(claim.clone(), native_claim_clock_ms() + 5_000);
    assert_eq!(
        host.exchange(transfer.clone()),
        json!({"status":"workbench_admission_held"})
    );
    let revoked = host.exchange(json!({"workbench_admission_claim":{"scope_changed":{
        "owner_generation":host.owner,"conversation_id":claim["conversation_id"],
    }}}));
    assert_eq!(revoked, json!({"status":"workbench_admission_revoked"}));
    for outcome in [host.exchange(send_claim(&claim)), host.exchange(transfer)] {
        assert_eq!(outcome["code"], "workbench_packet_binding_mismatch");
        assert!(
            !outcome
                .to_string()
                .contains("private_workbench_claim_sentinel")
        );
    }
    host.close();
}

#[cfg(all(windows, feature = "test-support"))]
#[test]
#[ignore = "one paid Claude turn through the standalone executable, by explicit authorization"]
fn paid_haiku_canary_through_standalone_claim() {
    use airkctl::contract::workbench_admission::{
        WorkbenchAdmissionClaim, WorkbenchAdmissionIssuer, native_claim_clock_ms,
    };
    use std::{
        path::PathBuf,
        time::{Duration, Instant},
    };

    let root = PathBuf::from(std::env::var_os("AIRK_WORKBENCH_ADMIT_CANARY_ROOT").unwrap());
    let root = root.canonicalize().unwrap();
    let executable = PathBuf::from(std::env::var_os("APPDATA").unwrap())
        .join("npm/node_modules/@anthropic-ai/claude-code/bin/claude.exe")
        .canonicalize()
        .unwrap();
    let mut host = AdmissionClient::open();
    let mut claim = fixture_claim(host.owner);
    let route = "Claude Code configured account";
    claim["packet"]["prompt"] = json!("Reply exactly WB1C_ADMIT_OK. Use no tools.");
    claim["packet"]["destination"] = json!(route);
    claim["binding"]["destination"] = json!(route);
    claim["binding"]["adapter_version"] = json!("claude-stream/1");
    claim["binding"]["executable"] = json!(executable);
    claim["binding"]["working_directory"] = json!(root);
    claim["binding"]["intended_write_folder"] = json!(root);
    let typed: WorkbenchAdmissionClaim = serde_json::from_value(claim.clone()).unwrap();
    let mut issuer = WorkbenchAdmissionIssuer::new(host.owner);
    let now = native_claim_clock_ms();
    let request = issuer
        .transfer(typed.clone(), &typed.captured_scope, now, now + 5_000)
        .unwrap();
    assert_eq!(
        host.exchange(serde_json::to_value(request).unwrap())["status"],
        "workbench_admission_held"
    );
    let admitted = host.exchange(send_claim(&claim));
    assert_eq!(admitted["status"], "turn");
    assert_eq!(
        admitted["turn"]["receipt"]["packet_sha256"],
        json!(typed.packet.packet_sha256())
    );
    assert_eq!(
        admitted["turn"]["receipt"]["read_scope_id"],
        json!(typed.packet.read_scope_id())
    );
    let deadline = Instant::now() + Duration::from_secs(70);
    let mut renewal = Instant::now() + Duration::from_secs(10);
    let read =
        json!({"read":{"conversation_id":claim["conversation_id"],"click_id":claim["click_id"]}});
    let settled = loop {
        if Instant::now() >= renewal {
            assert_eq!(
                host.exchange(json!({"renew_owner":{}}))["status"],
                "owner_renewed"
            );
            renewal = Instant::now() + Duration::from_secs(10);
        }
        let view = host.exchange(read.clone());
        if view["turn"]["stop_status"] == "stopped" {
            break view;
        }
        assert!(Instant::now() < deadline, "standalone turn did not settle");
    };
    host.close();
    let proof: Value =
        serde_json::from_slice(&std::fs::read(root.join("wire-receipt.json")).unwrap()).unwrap();
    println!("{proof}");
    assert_eq!(proof["stdin"].as_array().unwrap().len(), 1);
    assert_eq!(
        proof["stdin"][0]["attachment_bytes"],
        json!(typed.packet.attachment_bytes().len())
    );
    assert_eq!(
        proof["stdin"][0]["attachment_sha256"],
        json!(typed.packet.packet_sha256())
    );
    assert_eq!(proof["vendor"]["is_error"], false);
    assert_eq!(proof["vendor"]["num_turns"], 1);
    assert!(
        proof["vendor"]["total_cost_usd"]
            .as_f64()
            .is_some_and(|usd| usd <= 0.25)
    );
    assert_eq!(settled["turn"]["terminal_kind"], "completed");
    let text: String = settled["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|event| event["kind"] == "output")
        .filter_map(|event| event["text"].as_str())
        .collect();
    assert_eq!(text.trim(), "WB1C_ADMIT_OK");
}

#[cfg(windows)]
#[test]
fn workbench_open_native_stdio_refuses_unverified_packet() {
    use airk_ipc::frame::{read_frame, write_frame};
    use std::{process::Stdio, sync::mpsc, time::Duration};

    let mut child = launch_workbench(Stdio::piped(), Stdio::piped());
    let mut to_host = child.0.stdin.take().unwrap();
    let mut from_host = child.0.stdout.take().unwrap();
    let (replies, receiver) = mpsc::sync_channel(1);
    let reader = std::thread::spawn(move || {
        while let Ok(Some(reply)) = read_frame::<_, Value>(&mut from_host) {
            if replies.send(reply).is_err() {
                break;
            }
        }
    });
    let mut exchange = |request: Value| {
        let id = "00000000000000000000000000000001";
        write_frame(&mut to_host, &json!({"id":id,"request":request})).unwrap();
        let frame = receiver.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(frame["id"], id);
        frame["outcome"].clone()
    };
    assert_eq!(
        exchange(json!({"hello":{"protocol":1,"owner_kind":"browser_page"}}))["code"],
        "workbench_owner_unverified",
    );
    assert_eq!(
        exchange(json!({"hello":{"protocol":1,"owner_kind":"vscode_panel"}}))["status"],
        "hello",
    );
    assert_eq!(
        exchange(json!({"send":{
            "conversation_id":"20000000000000000000000000000001",
            "click_id":"30000000000000000000000000000001",
            "packet":{"unverified":"caller packet"},
            "adapter_id":"claude",
            "history":{"kind":"fresh"},
            "turn_kind":"work",
            "edit_mode":"automatic",
            "allow_subagents":false
        }}))["code"],
        "workbench_packet_binding_mismatch",
    );
    assert_eq!(
        exchange(json!({"close_owner":{}}))["status"],
        "owner_closed"
    );
    drop(to_host);
    assert!(child.0.wait().unwrap().success());
    reader.join().unwrap();
}
