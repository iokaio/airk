// SPDX-License-Identifier: Apache-2.0
//! Independent expectations for the proposed helper-initiated browser launch.
use serde_json::{Value, json};
use std::{fs, path::Path};

fn case(name: &str, input: Value, expected: Value) -> Value {
    json!({"name": name, "input": input, "expected": expected})
}

fn document() -> Value {
    let owner = "01010101010101010101010101010101";
    let other_owner = "02020202020202020202020202020202";
    let conversation = "03030303030303030303030303030303";
    let click = "04040404040404040404040404040404";
    let launch = "11".repeat(32);
    let bootstrap = "22".repeat(32);
    let page = "33".repeat(32);
    let launch_refusal = json!({
        "status":401,"code":"admin_launch_code_invalid","page_credentials_issued":0
    });
    let page_refusal = json!({
        "status":401,"code":"admin_session_invalid","claims_transferred":0,"vendor_sends":0
    });
    let binding_refusal = json!({
        "result":{"status":"workbench_packet_binding_mismatch"},
        "claims_transferred":0,"vendor_sends":0
    });
    let mut cases = vec![
        case(
            "helper_registers_before_browser_prepare",
            json!({"launcher":"human","connection":"native_fixture","live_same_user":true,
                "host_hello_owner_id":owner,"issued_at_ms":1000}),
            json!({"launch_deadline_ms":31000,"owner_generation":owner,"resident_process_starts":0,
                "agent_starts":0,"native_return":{"launch":launch}}),
        ),
        case(
            "same_origin_fetch_redeems_an_out_of_url_launch",
            json!({"navigation":"/admin/workbench","delivery":"verified_top_level_document",
                "post":"/admin/api/v1/workbench/launch",
                "body":{"schema":"airk.workbench.browser-launch/1","launch":launch},
                "has_live_admin_cookie":false,"at_ms":2000}),
            json!({"result":{"kind":"prepared","bootstrap":bootstrap,"expires_in_ms":29000,
                "csrf":"44".repeat(32)},"fresh_admin_session":true,"consumed_launch":true,
                "response_no_store":true,"helper_starts":0,"agent_starts":0}),
        ),
        case(
            "launch_reuses_shared_admin_session_without_rebinding_siblings",
            json!({"owner_id":owner,"sibling_owner_id":other_owner,"same_session":true,
                "live_pages_before":1,"delivery":"verified_top_level_document"}),
            json!({"distinct_page_csrf_proof":true,"existing_admin_cookie_valid":true,
                "existing_admin_proof_valid":true,"existing_a2_grant_retained":true,
                "sibling_lease_renewed":false,"sibling_page_credential_valid":true,
                "page_proof_authorizes_generic_admin_mutation":false}),
        ),
        case(
            "bind_uses_the_host_hello_generation_and_starts_page_lease",
            json!({"post":"/admin/api/v1/workbench/bootstrap","body":{"kind":"bind","bootstrap":bootstrap},
                "at_ms":30999,"current_admin_and_page_proof":true,"same_live_browser":true}),
            json!({"result":{"kind":"bound","page_credential":page,"owner_id":owner,"lease_ms":30000},
                "page_deadline_ms":60999,"consumed_bootstrap":true,"agent_starts":0}),
        ),
        case(
            "direct_navigation_and_legacy_prepare_cannot_start_a_helper",
            json!({"navigation":"/admin/workbench","native_launch":null,
                "legacy_prepare":{"kind":"prepare"}}),
            json!({"search_and_records_available_with_admin_access":true,
                "chat":{"available":false,"command":"airkctl workbench open"},
                "helper_starts":0,"agent_starts":0}),
        ),
        case(
            "bootstrap_refused_at_original_launch_deadline",
            json!({"exchange_at_ms":30000,"bind_at_ms":31000,"launch_issued_at_ms":1000}),
            json!({"status":401,"code":"admin_session_invalid","page_credentials_issued":0,
                "reserved_owner_released":true,"helper_shutdown_started":true}),
        ),
        case(
            "sibling_without_document_proof_cannot_claim_the_page",
            json!({"same_admin_cookie":true,"same_browser_process":true,
                "sibling_received_launch":false,"sibling_received_bootstrap":false,
                "sibling_received_page_credential":false}),
            json!({"page_claimed":false,"intended_launch_consumed":false,
                "intended_owner_unchanged":true,"agent_starts":0}),
        ),
        case(
            "launch_reservation_respects_total_and_session_caps",
            json!({"service_pending_and_live":16,"target_session_live":2}),
            json!({"service_registration_refused_without_new_reservation":true,
                "session_attach_refused_without_replacing_a_sibling":true,
                "resident_process_starts":0}),
        ),
        case(
            "launch_secret_channels_leave_no_history_or_referrer",
            json!({"navigation":"/admin/workbench","launch_exchange":"same_origin_fetch_post",
                "bind_exchange":"same_origin_fetch_post"}),
            json!({"secret_values_in_navigation_urls":0,"secret_values_in_history":0,
                "secret_values_in_referer":0,"secret_values_in_browser_storage":0,
                "secret_values_in_logs_or_diagnostics":0,"cookie_contains_page_credential":false}),
        ),
        case(
            "unqualified_document_delivery_fails_closed",
            json!({"mechanism":"ordinary_default_browser_url_open",
                "document_bound_secret_delivery_qualified":false}),
            json!({"launch_redeemable_from_url":false,"agent_chat_available":false,
                "secrets_in_url":0,"agent_starts":0}),
        ),
        case(
            "explicit_confirmation_only_sends_the_native_staged_preview",
            json!({"post":"/admin/api/v1/call/workbench.admission.claim","body":{
                "conversation_id":conversation,"click_id":click},
                "bound_page_credential":page,"staged_owner_generation":owner,
                "staged_scope_matches_current_a2":true}),
            json!({"native_order":["claim","send"],"native_target_generation":owner,
                "response_fields":["status"],"claim_fields_in_ui_body":0,
                "claim_bytes_in_page_response":0,"w1_or_w4_lease_fields_in_claim":0,
                "resident_agent_jobs":0,"temporary_helper_agent_jobs":1}),
        ),
        case(
            "other_page_refuses_before_native_transfer",
            json!({"body":{"conversation_id":conversation,"click_id":click},
                "page_owner_generation":other_owner,"staged_owner_generation":owner,
                "staged_scope_matches_current_a2":true}),
            page_refusal,
        ),
        case(
            "changed_a2_scope_invalidates_the_staged_click",
            json!({"owner_id":owner,"click_id":click,"staged_scope_matches_current_a2":false}),
            binding_refusal.clone(),
        ),
        case(
            "repeated_confirmation_cannot_transfer_or_send_again",
            json!({"owner_id":owner,"click_id":click,"already_transferred":true,
                "receipt_retained":false}),
            json!({"result":{"status":"unknown"},"claims_transferred":0,"vendor_sends":0}),
        ),
        case(
            "elapsed_private_claim_refuses_on_the_bound_host",
            json!({"owner_id":owner,"click_id":click,"launch_and_page_live":true,
                "private_claim_deadline_ms":3000,"send_at_ms":3000}),
            binding_refusal,
        ),
        case(
            "attempted_packet_or_claim_substitution_is_malformed",
            json!({"closed_confirmation_body_fields":["conversation_id","click_id"],
                "unexpected_fields_checked":["claim_id","packet","owner_generation","grant","window_lease"]}),
            json!({"status":400,"code":"admin_malformed_request","claims_transferred":0,"vendor_sends":0}),
        ),
    ];
    for reason in [
        "replayed_launch",
        "foreign_native_connection",
        "expired_launch",
        "helper_replaced_before_exchange",
    ] {
        cases.push(case(
            reason,
            json!({"launch":launch,"failure":reason}),
            launch_refusal.clone(),
        ));
    }
    for trigger in [
        "helper_channel_eof",
        "browser_process_lost",
        "admin_logout",
        "service_replaced",
        "owner_replaced",
        "tab_silent_through_page_deadline",
    ] {
        cases.push(case(
            trigger,
            json!({"owner_id":owner,"trigger":trigger,"other_owner_id":other_owner}),
            json!({"owner_authority_revoked":true,"pending_claims_discarded":true,
                "helper_drains_own_agent_tree":true,"helper_exits_after_teardown":true,
                "resident_process_kills":0,"automatic_vendor_sends":0,
                "unconfirmed_outcome":"unknown","other_session_rebound":false}),
        ));
    }
    json!({
        "schema":"airk.workbench.browser-launch.proposal-cases/1",
        "status":"proposal",
        "limits":{"launch_and_bind_ms":30000,"bound_page_ms":30000,
            "per_admin_session":2,"service_including_pending":16},
        "cases":cases
    })
}

#[test]
fn emit_browser_launch_proposal_cases() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/split/i3/workbench_browser_launch_proposal.json");
    let expected = document();
    if std::env::var_os("AIRK_WRITE_WORKBENCH_LAUNCH_PROPOSAL").as_deref()
        == Some(std::ffi::OsStr::new("1"))
    {
        fs::write(
            &file,
            format!("{}\n", serde_json::to_string_pretty(&expected).unwrap()),
        )
        .unwrap();
    }
    let retained: Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    assert_eq!(
        retained, expected,
        "Workbench browser launch proposal drift"
    );
}
