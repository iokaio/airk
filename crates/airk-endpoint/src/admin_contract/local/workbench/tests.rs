// SPDX-License-Identifier: Apache-2.0
use super::*;

#[test]
fn browser_confirmation_can_only_address_the_click() {
    let id = "01010101010101010101010101010101";
    let mut good = serde_json::json!({"conversation_id":id,"click_id":id});
    assert!(matches!(
        decode("workbench.admission.claim", good.to_string().as_bytes()),
        Ok(BrowserWorkbenchCall::Confirm(_))
    ));
    for key in [
        "packet",
        "claim",
        "captured_scope",
        "current_scope",
        "owner_generation",
        "window_lease",
    ] {
        good[key] = serde_json::Value::Null;
        assert!(matches!(
            decode("workbench.admission.claim", good.to_string().as_bytes()),
            Err(AdminCode::AdminMalformedRequest)
        ));
        good.as_object_mut().unwrap().remove(key);
    }
    let array = serde_json::json!([id, id]);
    assert!(matches!(
        decode("workbench.admission.claim", array.to_string().as_bytes()),
        Err(AdminCode::AdminMalformedRequest)
    ));
}

fn permission_decision(choice: &str) -> BrowserPermissionDecision {
    BrowserPermissionDecision {
        owner_generation: Incarnation::from_bytes([1; 16]),
        conversation_id: Incarnation::from_bytes([2; 16]),
        click_id: Incarnation::from_bytes([3; 16]),
        permission_id: Incarnation::from_bytes([4; 16]),
        choice_id: choice.into(),
    }
}

#[test]
fn browser_permission_decision_is_project_scoped_and_closed() {
    use crate::admin_contract::local::{LocalRoute, Space, route};
    let path = format!(
        "/admin/api/v1/spaces/prj_{}/call/{PERMISSION_DECISION_OPERATION}",
        Incarnation::from_bytes([5; 16])
    );
    let admitted = route(&path).unwrap();
    assert!(matches!(
        admitted,
        LocalRoute::Call {
            space: Space::Project(_),
            operation: PERMISSION_DECISION_OPERATION,
        }
    ));
    assert!(admitted.requires_retained_peer());
    assert!(
        route(&format!(
            "/admin/api/v1/call/{PERMISSION_DECISION_OPERATION}"
        ))
        .is_none()
    );

    let mut request = serde_json::to_value(permission_decision("allow")).unwrap();
    let decode_request = |request: &serde_json::Value| {
        decode(
            PERMISSION_DECISION_OPERATION,
            request.to_string().as_bytes(),
        )
    };
    assert!(matches!(
        decode_request(&request),
        Ok(BrowserWorkbenchCall::DecidePermission(BrowserPermissionDecision { choice_id, .. }))
            if choice_id == "allow"
    ));
    request["vendor_request_id"] = serde_json::json!("forged");
    assert!(matches!(
        decode_request(&request),
        Err(AdminCode::AdminMalformedRequest)
    ));
    request.as_object_mut().unwrap().remove("vendor_request_id");
    request.as_object_mut().unwrap().remove("owner_generation");
    assert!(matches!(
        decode_request(&request),
        Err(AdminCode::AdminMalformedRequest)
    ));
}

#[test]
fn emit_browser_permission_semantic_cases() {
    use serde_json::{Value, json};
    let decision = permission_decision("allow");
    let outcome = BrowserPermissionOutcome::PermissionRelayed {
        permission_id: decision.permission_id,
    };
    let stale = json!({"ok":false,"error":{"code":"workbench_permission_stale"}});
    let cases = json!({
        "operation": PERMISSION_DECISION_OPERATION,
        "cases": [
            {"name":"accept", "request":decision, "expected":{"ok":true,"result":outcome}},
            {"name":"duplicate", "request":decision, "expected":stale},
            {"name":"wrong_option", "request":permission_decision("always_allow"),
             "expected":{"ok":false,"error":{"code":"workbench_permission_choice_refused"}}},
            {"name":"expired", "request":decision, "expected":stale},
            {"name":"stopped", "request":decision, "expected":stale},
        ],
    });
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/split/i3/browser_permission_cases.json");
    if std::env::var("AIRK_WRITE_BROWSER_PERMISSION_CASES").as_deref() == Ok("1") {
        std::fs::write(
            &path,
            format!("{}\n", serde_json::to_string_pretty(&cases).unwrap()),
        )
        .unwrap();
    }
    let retained: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(retained, cases);
}
